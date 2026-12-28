//! Which control on the screen a sentence means: "go to the settings" presses "Preferences". Each word that says something has to
//! be found in the name of the control, and only one control may have them all. A press that sends, buys, deletes or agrees to
//! something is never made here. What is said in other words is left to `small.rs`.

use super::words::{self, Word, has, plain};
use crate::quiet::elements::Listed;
use std::sync::LazyLock;

/// Whoever says more than this wants more than one press.
const LONGEST: usize = 12;
/// A name with more words is no longer what a control does.
const TITLE: usize = 5;
const PRESSED: [&str; 8] = ["button", "link", "tab", "menuitem", "menu", "checkbox", "radio", "row"];

/// What all people say for the same press, and how programs call it.
#[rustfmt::skip]
const SAID: &[(&[&str], &[&str])] = &[
    (&["write|compose|start|create|new a? new? mail|email|message", "compose a? new? mail|email|message", "new mail|email|message"],
     &["compose", "new mail", "new email", "new message", "write", "compose mail"]),
    (&["answer|reply", "answer|reply to? this|that|the|it|him|her|them mail|email|message|one?"], &["reply", "answer"]),
    (&["mute|silence", "mute|silence it|this|that|the video|sound|song|music?", "turn|switch off the? sound|volume|audio",
       "turn|switch the? sound|volume|audio off", "sound off"], &["mute", "mute sound", "sound off"]),
    (&["unmute", "unmute it|this|that|the video|sound|song|music?", "turn|switch on the? sound|volume|audio",
       "turn|switch the? sound|volume|audio back? on", "sound on"], &["unmute", "unmute sound", "sound on"]),
    (&["mute me|myself", "mute my|the mic|microphone", "turn|switch off my|the mic|microphone", "turn|switch my|the mic|microphone off", "mic|microphone off"],
     &["mute", "mute microphone", "mute mic", "mute my audio", "mute audio", "turn off microphone", "turn microphone off", "turn off mic"]),
    (&["unmute me|myself", "unmute my|the mic|microphone", "turn|switch on my|the mic|microphone", "turn|switch my|the mic|microphone back? on", "mic|microphone on"],
     &["unmute", "unmute microphone", "unmute mic", "unmute my audio", "unmute audio", "turn on microphone", "turn microphone on", "turn on mic"]),
    (&["turn|switch off my|the camera|video|cam", "turn|switch my|the camera|video|cam off", "camera|cam off"],
     &["turn off camera", "turn camera off", "camera off", "turn off video", "stop video"]),
    (&["turn|switch on my|the camera|video|cam", "turn|switch my|the camera|video|cam back? on", "camera|cam on"],
     &["turn on camera", "turn camera on", "camera on", "turn on video", "start video"]),
    (&["like it|this|that|the? one|video|post|song?", "give it|this|that|him|her|them? a like|heart", "give it|this|that a? thumbs up", "thumbs up"],
     &["like", "like this video", "thumbs up", "heart", "add to liked songs"]),
    (&["full screen|fullscreen", "make|show|put it|this|that|the video? bigger? full screen|fullscreen", "go|switch to? full screen|fullscreen"],
     &["full screen", "fullscreen", "enter full screen", "enter fullscreen"]),
    (&["leave|exit|quit|close full screen|fullscreen", "get|go out of full screen|fullscreen"],
     &["exit full screen", "exit fullscreen", "exit full screen mode"]),
    (&["skip", "skip it|this|that|the ad|ads|advert|advertisement|commercial?", "skip ad|ads"], &["skip", "skip ad", "skip ads", "skip advert"]),
    (&["dark mode", "make|turn|switch|put it|this|everything to? dark", "turn|switch|change to? to? the? dark mode|theme", "turn|switch on the? dark mode|theme"],
     &["dark", "dark mode", "dark theme"]),
    (&["light mode", "make|turn|switch|put it|this|everything to? light", "turn|switch|change to? to? the? light mode|theme", "turn|switch on the? light mode|theme"],
     &["light", "light mode", "light theme"]),
    (&["next song|track|one?", "play the next song|track|one", "skip this|the song|track"], &["next", "next song", "next track", "skip forward", "skip"]),
    (&["previous|last song|track", "play the previous|last song|track|one", "one song|track back"], &["previous", "previous song", "previous track", "skip back"]),
    (&["shuffle", "shuffle it|this|that|them", "turn|switch on the? shuffle|random", "turn|switch shuffle on"], &["shuffle", "enable shuffle", "shuffle play", "turn on shuffle"]),
    (&["refresh|reload", "refresh|reload it|this|that|the page|list|inbox?", "look|check for new mail|mails|emails|messages"], &["refresh", "reload", "check for new mail", "get mail", "get new mail"]),
    (&["raise my|the hand", "put my|the hand up"], &["raise hand", "raise your hand", "raise my hand"]),
    (&["lower my|the hand", "put my|the hand down"], &["lower hand", "lower your hand", "lower my hand"]),
    (&["give it|this|that|him|her|them a? star", "star it|this|that|the? one|mail|email|message|page|file?"], &["star", "add star"]),
    (&["save it|this|that|the? file? under|with another|a|different|new different|new? name", "save as"], &["save as"]),
    (&["leave|add|write|make a? comment here?", "comment here|on? this|it?"], &["comment", "add comment", "add a comment"]),
    (&["make it|this|that|everything a? bit|little? bigger|larger"], &["zoom in"]),
    (&["make it|this|that|everything a? bit|little? smaller"], &["zoom out"]),
    (&["go? back to? today", "go|jump to today"], &["today"]),
    (&["center|centre it|this|that|them|the text|title?", "put it|this|that|them|the text|title? in the middle|center|centre"],
     &["center", "center align", "align center", "center text"]),
];

/// Words for the same thing. Only such as programs mix up.
#[rustfmt::skip]
const SAME: &[&[&str]] = &[
    &["settings", "preferences", "options", "configuration"], &["subtitles", "captions"], &["cart", "basket", "bag"],
    &["picture", "image", "photo"], &["favourites", "favorites", "bookmarks", "starred"], &["center", "centre", "middle"],
    &["participants", "people", "members"], &["mic", "microphone"], &["random", "shuffle"], &["film", "movie"],
    &["colour", "color"], &["info", "information", "details"], &["mail", "email"], &["account", "profile"],
    &["wifi", "wlan"], &["screen", "display"], &["song", "track"], &["help", "support"], &["answer", "reply"],
    &["numbers", "numbered"], &["bullets", "bulleted", "bullet"], &["history", "recent"], &["home", "start"],
];
/// Whoever says one of them does not mean a control that says only the other.
#[rustfmt::skip]
const AGAINST: &[(&str, &str)] = &[
    ("on", "off"), ("enable", "disable"), ("show", "hide"), ("in", "out"), ("next", "previous"), ("up", "down"), ("left", "right"),
    ("light", "dark"), ("start", "stop"), ("play", "pause"), ("expand", "collapse"), ("newer", "older"), ("first", "last"),
    ("next", "back"), ("forward", "back"), ("like", "dislike"), ("mute", "unmute"), ("lock", "unlock"), ("pin", "unpin"),
    ("star", "unstar"), ("read", "unread"), ("on", "stop"), ("follow", "unfollow"), ("save", "unsave"), ("bigger", "smaller"),
    ("increase", "decrease"), ("more", "less"), ("top", "bottom"), ("before", "after"), ("import", "export"), ("show", "less"),
    ("open", "close"), ("add", "remove"), ("select", "deselect"), ("undo", "redo"), ("day", "night"), ("everyone", "me"),
];
/// The first word of what one press can do. They say nothing about which control it is.
#[rustfmt::skip]
const OPENS: &[&str] = &[
    "open", "show", "go", "click", "press", "tap", "hit", "push", "select", "choose", "pick", "switch", "take", "jump", "visit",
    "view", "see", "bring", "launch", "get",
];
/// The same, but the control may say it too: "start the render", "play the video about knives".
#[rustfmt::skip]
const DOES: &[&str] = &[
    "start", "turn", "change", "use", "watch", "run", "begin", "put", "set", "make", "check", "enable", "disable", "activate",
];
/// These say what is to be done, and have to stand on the control.
#[rustfmt::skip]
const EXACT: &[&str] = &[
    "archive", "print", "sort", "filter", "mark", "save", "download", "copy", "paste", "undo", "redo", "zoom", "play", "pause",
    "render", "export", "import", "expand", "collapse", "star", "pin", "snooze", "refresh", "reload", "preview", "edit", "group",
    "align", "insert", "add", "create", "skip", "mute", "unmute", "raise", "lower", "reply", "forward", "like", "listen",
    "unpin", "unstar", "duplicate", "crop", "rotate", "flip", "shuffle", "repeat", "hide", "minimize", "maximize",
];
/// The same for what others see at once, what costs something, or what nobody can take back.
#[rustfmt::skip]
const DONE: &[&str] = &[
    "answer", "assign", "bid", "bookmark", "broadcast", "claim", "commit", "connect", "convert", "deny", "detach", "dial", "disconnect",
    "dismiss", "empty", "enrol", "enroll", "execute", "force", "forget", "generate", "ignore", "lock", "notify", "pair", "place", "push",
    "rate", "react", "reboot", "redeem", "register", "reject", "release", "renew", "repost", "request", "restore", "resume", "retry",
    "retweet", "revert", "roll", "scan", "sell", "sleep", "spend", "stream", "swap", "sync", "tip", "trade", "unlink", "unlock",
    "unpair", "upgrade", "vote", "wipe",
];
/// What a button shows when it is called so, and the words that stand beside it.
#[rustfmt::skip]
const SHOWN: &[&str] = &[
    "about", "account", "activity", "agenda", "album", "all", "analytics", "app", "article", "artist", "calendar", "cart", "category",
    "categories", "channel", "chat", "contact", "customer", "dashboard", "detail", "document", "documentation", "draft", "event", "faq",
    "favorite", "favourite", "file", "folder", "gallery", "game", "groups", "help", "history", "home", "image", "inbox", "info",
    "information", "invoice", "library", "libraries", "main", "map", "member", "menu", "message", "more", "music", "news", "note",
    "notification", "open", "option", "overview", "page", "participant", "people", "photo", "picture", "playlist", "preference",
    "product", "profile", "project", "report", "score", "see", "setting", "show", "sidebar", "song", "statistic", "summary", "support",
    "task", "team", "the", "timeline", "user", "video", "view", "weather", "wishlist", "your",
];
/// They say nothing by themselves about which control it is.
#[rustfmt::skip]
const FILLS: &[&str] = &[
    "the", "a", "an", "this", "that", "these", "those", "it", "its", "them", "my", "me", "i", "you", "your", "our", "we", "us",
    "to", "at", "of", "for", "from", "with", "about", "by", "as", "one", "ones", "there", "here", "over", "up", "on", "in", "into",
    "onto", "is", "be", "called", "named", "says", "saying", "where", "which", "some", "bit", "little", "please", "now", "his",
    "her", "their", "again", "just", "quickly", "thing", "page", "button", "link", "tab", "row", "item", "window", "app", "list",
    "section", "menu", "screen", "video", "clip", "mail", "email", "message", "chat", "conversation", "song", "file", "folder",
    "article", "post", "view", "mode", "site", "website", "entry", "program", "application", "part", "area", "side",
    "field", "box", "icon", "film", "movie", "whole", "entire", "full", "new", "appointment", "event", "meeting", "product", "result", "playlist", "channel", "document", "picture",
];
/// With one of these the sentence asks for more than a press, or for something else each time.
#[rustfmt::skip]
const MORE: &[&str] = &[
    "and", "then", "or", "but", "not", "dont", "no", "never", "without", "instead", "except", "than", "rather", "if", "when",
    "until", "while", "after", "every", "each", "both", "any", "other", "another", "rest", "same", "everything", "everyone",
    "cheapest", "best", "newest", "oldest", "latest", "biggest", "smallest", "longest", "shortest", "nearest", "most", "least",
    "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth", "last", "1st", "2nd", "3rd",
    "4th", "5th", "6th", "tomorrow", "tonight", "later", "because", "so", "him", "wait", "actually", "sorry", "nope", "nah",
    "percent", "seconds", "minutes", "times", "away", "only", "them", "until",
];

/// Somebody tells something: "I dislike it", "that is a new window".
#[rustfmt::skip]
const SPEAKS: &[&str] = &[
    "i", "im", "ive", "id", "we", "were", "you", "youre", "he", "she", "they", "it", "its", "this", "that", "thats", "there",
    "theres", "these", "those", "my", "your", "our", "his", "her",
];

/// What has a letter or a number: "appendix a", "track one".
#[rustfmt::skip]
const COUNTED: &[&str] = &[
    "track", "part", "chapter", "section", "step", "level", "layer", "line", "column", "row", "slide", "season", "episode", "lesson",
    "unit", "camera", "monitor", "display", "screen", "group", "room", "floor", "gate", "table", "number", "version", "volume",
    "act", "scene", "day", "week", "channel", "question", "exercise", "appendix", "page", "tab", "option",
];

/// The control that a sentence names.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Named {
    pub at: usize,
    /// The words leave no doubt: "click on part five", or what everybody says for "Refresh".
    pub is_certain: bool,
}

/// Which of the controls the sentence names, if that is clear. `app` is the program that shows it.
pub fn fit(words: &[Word], app: &str, controls: &[Listed]) -> Option<Named> {
    if let Some(at) = by_place(words, controls) {
        return Some(Named { at, is_certain: true });
    }
    let order = Order::read(words)?;
    let known = SAID.iter().filter(|(said, _)| words::begins(order.words, said) == Some(order.words.len()));
    let names: Vec<&str> = known.flat_map(|(_, names)| names.iter().copied()).collect();
    if !names.is_empty() {
        // Their names are known, so none of them does any harm.
        let has_it = |one: &Listed| is_control(one) && names.contains(&bare(&one.label).join(" ").as_str());
        let mut fits = (0..controls.len()).filter(|&at| has_it(&controls[at]));
        if let (Some(at), None) = (fits.next(), fits.next()) {
            return Some(Named { at, is_certain: true });
        }
    }
    if order.words.len() == 1 {
        // Only what is called just that: "crop" is a button, "home" can be an answer.
        let word = order.words[0].plain.as_str();
        let is_it = |one: &Listed| is_control(one) && bare(&one.label) == [word];
        let mut fits = (0..controls.len()).filter(|&at| is_it(&controls[at]));
        let (Some(at), None) = (fits.next().filter(|_| has(EXACT, word)), fits.next()) else { return None };
        return may_press(order.words, controls, at).then_some(Named { at, is_certain: true });
    }
    order.find(&plain(app), controls)
}

/// "Click on the second link", "open the third tab", "go to the fifth chapter".
fn by_place(words: &[Word], controls: &[Listed]) -> Option<usize> {
    const PLACES: [&str; 10] =
        ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth"];
    let mut words = trimmed(words)?;
    if has(OPENS, &words.first()?.plain) {
        words = &words[1..];
    }
    while words.first().is_some_and(|word| has(&["on", "to", "the"], &word.plain)) {
        words = &words[1..];
    }
    let [place, noun] = words else { return None };
    let place = PLACES.iter().position(|word| *word == place.plain)?;
    let noun = noun.plain.as_str();
    let mut fits: Vec<usize> = (0..controls.len()).filter(|&at| is_control(&controls[at])).collect();
    if has(&["link", "tab"], noun) {
        fits.retain(|&at| controls[at].role == noun && (noun == "tab" || controls[at].page));
        return fits.get(place).copied().filter(|&at| can_be_pressed(&controls[at]));
    }
    // "Chapter 5", or "Why the sea is salty, part 5".
    let number = (place + 1).to_string();
    fits.retain(|&at| bare(&controls[at].label).windows(2).any(|two| two[0] == noun && two[1] == number));
    let [at] = fits[..] else { return None };
    can_be_pressed(&controls[at]).then_some(at)
}

/// Without what is only polite.
pub fn trimmed(all: &[Word]) -> Option<&[Word]> {
    let words = &all[words::lead_in(all).0..];
    let end = (1..words.len()).find(|&at| words::tail(&words[at..]) == words.len() - at);
    Some(&words[..end.unwrap_or(words.len())]).filter(|words| !words.is_empty())
}

/// Whether a press of this control can do what they say, and does no harm if it was not meant. Two with one name are never pressed.
pub fn may_press(words: &[Word], controls: &[Listed], at: usize) -> bool {
    let one = &controls[at];
    let is_only = controls.iter().filter(|other| is_control(other) && other.label == one.label).count() == 1;
    can_be_pressed(one) && is_only && !is_against(words, one) && is_state(words, one) && !is_other_number(words, one)
}

/// Whether these words are the name of this control, so that it can be pressed before somebody has finished. No other one may have them
/// all in its name, since "the settings" can become "the settings of the printer".
pub fn is_called(thing: &[Word], controls: &[Listed], at: usize) -> bool {
    let name = plain(&controls[at].label);
    let named = |word: &str| name.iter().any(|other| other == word);
    let mut own: Vec<&str> = thing.iter().map(|word| word.plain.as_str()).filter(|word| !is_fill(word)).collect();
    // "Go to my list": here it is what they mean.
    if own.is_empty() {
        own = thing.iter().map(|word| word.plain.as_str()).filter(|word| has(nouns(), word)).collect();
    }
    let asks_more = |word: &Word| has(MORE, &word.plain) || is_risky(&word.plain);
    // "A new design" is not the one that is there, but "New design".
    let is_another = |word: &Word| has(&["a", "an", "new"], &word.plain) && !named("new");
    if own.is_empty()
        || !own.iter().all(|word| named(word))
        || thing.iter().any(|one| asks_more(one) || is_another(one))
    {
        return false;
    }
    // "Dentist, Tuesday 9:00", "Drafts 3" and "report.pdf" are called "Dentist", "Drafts" and "report".
    let is_said = |word: &String| {
        own.contains(&word.as_str()) || is_fill(word) || has(FILES, word) || word.chars().all(|c| c.is_ascii_digit())
    };
    let is_whole = |part: Vec<String>| part.iter().any(|word| own.contains(&word.as_str())) && part.iter().all(is_said);
    let parts = controls[at].label.split([',', ':', ';', '|', '·', '•', '\u{2013}', '\u{2014}', '(', ')']);
    // Or two words of a long name, one behind the other.
    let is_enough =
        parts.map(plain).any(is_whole) || own.len() > 1 && name.windows(own.len()).any(|some| some.iter().eq(&own));
    let has_all = |other: &Listed| {
        let name: Vec<String> = plain(&other.label).iter().map(|word| short(word)).collect();
        own.iter().all(|word| name.iter().any(|other| is_alike(&short(word), other)))
    };
    let could_be = |other: usize| other != at && can_be_meant(&controls[other]) && has_all(&controls[other]);
    is_enough && !(0..controls.len()).any(could_be)
}

/// It says nothing by itself about what is meant.
pub fn is_fill(word: &str) -> bool {
    has(FILLS, word) || has(FILLS, word.trim_end_matches('s'))
}

/// These words are only the end of this name: "folder" behind "go to the junk", or "Funk" behind "open the chat with Lea".
pub fn ends(all: &[Word], name: &str) -> bool {
    const TOO: &[&str] = &["settings", "one", "ones"];
    // "New mail", "full screen" and "next page" are orders of their own.
    const NOT: &[&str] = &["full", "whole", "entire"];
    let name = plain(name);
    let is_end = |word: &Word| {
        let word = word.plain.as_str();
        let is_noun = has(nouns(), word) || has(nouns(), word.trim_end_matches('s'));
        let is_named = name.iter().any(|other| other == word) && !has(words::VERBS, word);
        let is_other = [words::MOMENT, words::VAGUE, words::SMALL, NOT].iter().any(|all| has(all, word));
        // The ear hears a sentence once more at its end, and then a word more can stand before the name.
        has(TOO, word) || !is_other && (is_noun || is_named || has(words::ARTICLES, word))
    };
    let is_more = all.first().is_some_and(|word| has(words::LINKS, &word.plain));
    // "View the list" is an order, and "view" alone can be the end of "member view".
    let is_order = |words: &[Word]| words.len() > 1 && has(OPENS, &words[0].plain);
    !is_more && trimmed(all).is_some_and(|words| !is_order(words) && words.iter().all(is_end))
}

/// It only opens or shows something, so it does no harm if they go on and mean something else. A button can do anything, so it has to be
/// called by what it shows. Menus and what an app or a page lists are opened by a press, unless the name begins with something that is
/// done.
pub fn only_shows(one: &Listed) -> bool {
    let name = plain(&one.label);
    let shows = |word: &String| {
        has(SHOWN, word) || has(SHOWN, word.trim_end_matches('s')) || word.chars().all(|c| c.is_ascii_digit())
    };
    let is_done = |word: &String| [words::VERBS, DOES, EXACT, DONE].iter().any(|all| has(all, word));
    let is_shown = match one.role {
        "link" | "row" | "tab" | "menu" => name.first().is_some_and(|first| shows(first) || !is_done(first)),
        "button" | "menuitem" => name.iter().all(shows),
        _ => false,
    };
    is_shown && !name.iter().any(|word| is_risky(word)) && !records(&name)
}

/// The names for what an app shows, such as "page" and "screen".
fn nouns() -> &'static [&'static str] {
    &FILLS[FILLS.iter().position(|&word| word == "page").unwrap_or(0)..]
}

/// What the tiny model gets to choose from: also what may not be pressed, or is typed into or dragged, since that can be the one that
/// they mean.
pub fn can_be_meant(one: &Listed) -> bool {
    let is_moved =
        ["field", "slider", "combobox", "stepper"].contains(&one.role) && one.enabled && !one.label.trim().is_empty();
    is_control(one) || is_moved
}

/// "Ten percent", and it says "Slow 50%".
fn is_other_number(words: &[Word], one: &Listed) -> bool {
    const TENS: [&str; 9] = ["ten", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let read = |word: &str| -> Option<String> {
        let digits: String = word.chars().take_while(char::is_ascii_digit).collect();
        let small = NUMBERS.iter().position(|number| *number == word).map(|at| at.to_string());
        let tens = TENS.iter().position(|number| *number == word).map(|at| ((at + 1) * 10).to_string());
        Some(digits).filter(|digits| !digits.is_empty()).or(small).or(tens)
    };
    // "The one from Anna" is no number.
    let said: Vec<String> =
        words.iter().filter(|word| word.plain != "one").filter_map(|word| read(&word.plain)).collect();
    let named: Vec<String> = plain(&one.label).iter().filter_map(|word| read(word)).collect();
    !said.is_empty() && !named.is_empty() && !said.iter().any(|number| named.contains(number))
}

/// A sentence that one press can carry out.
struct Order<'a> {
    words: &'a [Word],
    /// What says which control it is, in short forms.
    own: Vec<String>,
    /// The same for words that need not be found.
    may: Vec<String>,
    is_verb: bool,
    /// "The mail from Anna", "the one about knives".
    is_one_of: bool,
    /// What they mean is said only by a word such as "page" or "screen".
    is_vague: bool,
}

impl<'a> Order<'a> {
    fn read(all: &'a [Word]) -> Option<Order<'a>> {
        let words = trimmed(all)?;
        let first = words.first()?.plain.as_str();
        let is_said = SAID.iter().any(|(said, _)| words::begins(words, said) == Some(words.len()));
        let is_verb = has(OPENS, first) || has(DOES, first) || has(EXACT, first);
        let is_one = words.len() <= LONGEST && words[..words.len() - 1].iter().all(|word| !word.ends_sentence);
        let asks_more = words.iter().any(|word| has(MORE, &word.plain) || is_risky(&word.plain));
        // Without a verb two words are the least: a single one can be anything that somebody says in the room.
        if !is_one
            || (!is_said
                && (asks_more || has(words::ASKS, first) || (!is_verb && (words.len() < 2 || has(SPEAKS, first)))))
        {
            return None;
        }
        let is_one_of = words.iter().any(|word| has(&["from", "by", "about", "with", "of"], &word.plain));
        let mut order = Order { words, own: Vec::new(), may: Vec::new(), is_verb, is_one_of, is_vague: false };
        for (at, word) in words.iter().enumerate() {
            let (word, short) = (word.plain.as_str(), short(&word.plain));
            let is_counted = |at: usize| has(COUNTED, &words[at].plain);
            let is_last = at > 0 && at + 1 == words.len();
            // The "a" of "appendix a", the "one" of "track one", and the "part" of "part five". Of a page only its number is shown.
            let tells_which = is_last && (word == "a" || (word == "one" && is_counted(at - 1)))
                || at + 2 == words.len() && word != "page" && is_counted(at) && is_number(&words[at + 1].plain);
            let is_free =
                !tells_which && ((at == 0 && (has(OPENS, word) || has(DOES, word))) || is_fill(word) || word == "back");
            if is_free { order.may.push(short) } else { order.own.push(short) }
        }
        // "Go to the list": here it is what they mean.
        if order.own.is_empty() && has(OPENS, first) {
            order.is_vague = true;
            order.own =
                words[1..].iter().filter(|word| has(nouns(), &word.plain)).map(|word| short(&word.plain)).collect();
        }
        Some(order)
    }

    fn find(&self, app: &[String], controls: &[Listed]) -> Option<Named> {
        if self.own.is_empty() {
            return None;
        }
        let app: Vec<String> = app.iter().map(|word| short(word)).collect();
        // Which have all words, and how much of their name was said.
        let mut fits: Vec<(usize, f64, bool)> = Vec::new();
        // Also what may not be pressed can be the one that they mean.
        let mut is_unsure = false;
        for (at, one) in controls.iter().enumerate().filter(|(_, one)| is_control(one)) {
            let name: Vec<String> = bare(&one.label).iter().map(|word| short(word)).collect();
            let is_in = |word: &String| name.iter().any(|other| is_same(word, other));
            // Whatever plays opens with a click on a page. Elsewhere a click only selects it.
            let plays = |word: &str| one.role == "link" && has(&["play", "listen"], word);
            let missing = self.own.iter().filter(|word| !is_in(word) && !app.contains(word) && !plays(word)).count();
            if missing > 0 || !self.own.iter().any(is_in) {
                continue;
            }
            if is_against(self.words, one) || !is_state(self.words, one) || !can_be_pressed(one) {
                is_unsure = true;
            } else {
                let said = name.iter().filter(|word| self.own.iter().chain(&self.may).any(|own| is_same(own, word)));
                let is_literal = self.own.iter().all(|word| name.contains(word) || app.contains(word));
                fits.push((at, said.count() as f64 / name.len() as f64, is_literal));
            }
        }
        fits.sort_by(|a, b| b.1.total_cmp(&a.1));
        // "Settings" is "Settings" before it is "Preferences".
        if fits.iter().filter(|fit| fit.1 >= 1.0 && fit.2).count() == 1 {
            fits.retain(|fit| fit.1 < 1.0 || fit.2);
        }
        let whole = fits.iter().filter(|fit| fit.1 >= 1.0).count();
        // Without a verb only the whole name counts: "full screen", but not "the garden is lovely".
        // "The one from Diana Ross" is not Diana Ross.
        let is_clear = if whole == 1 && !(self.is_one_of && fits.len() > 1) {
            true
        } else {
            fits.len() == 1 && self.is_verb && !self.is_vague
        };
        let &(at, _, is_literal) = fits.first().filter(|_| is_clear && !is_unsure)?;
        let clicks = has(&["click", "press", "tap", "hit"], &self.words[0].plain);
        may_press(self.words, controls, at).then_some(Named { at, is_certain: clicks && is_literal })
    }
}

/// "Turn on the subtitles", and it says "Turn off subtitles", since they are on.
fn is_against(words: &[Word], one: &Listed) -> bool {
    let name = bare(&one.label);
    let said = |word: &str| words.iter().any(|own| own.plain == word);
    let named = |word: &str| name.iter().any(|own| own == word);
    let is_one = |a: &str, b: &str| said(a) && !said(b) && named(b) && !named(a);
    AGAINST.iter().any(|(a, b)| is_one(a, b) || is_one(b, a))
        || (!said("off") && named("off") && !words.iter().any(|word| has(&["stop", "disable"], &word.plain)))
}

/// A box that is ticked already would be cleared by a press.
fn is_state(words: &[Word], one: &Listed) -> bool {
    let said = |list: &[&str]| words.iter().any(|own| has(list, &own.plain));
    // "Turn on the captions" and "captions on", but not "the words on the screen".
    let turns = said(&["turn", "switch", "put", "flip", "keep", "have", "leave", "get"])
        || words.last().is_some_and(|word| word.plain == "on");
    let (off, on) = (
        said(&["off", "disable", "uncheck", "untick"]),
        said(&["enable", "check", "tick", "activate"]) || said(&["on"]) && turns,
    );
    let is_set = one.value.as_deref().map(|value| ["1", "true", "on", "yes"].contains(&value.to_lowercase().as_str()));
    match one.role {
        "checkbox" if off => is_set == Some(true),
        "checkbox" if on => is_set == Some(false),
        "radio" | "tab" => !off,
        _ => true,
    }
}

fn is_control(one: &Listed) -> bool {
    one.enabled && PRESSED.contains(&one.role) && !one.label.trim().is_empty()
}

/// The name of a mail or an article can say anything, and to open it does no harm.
fn can_be_pressed(one: &Listed) -> bool {
    let name = plain(&one.label);
    let is_entry = ["link", "row", "tab"].contains(&one.role);
    // "Trash 3" opens the folder, while the button "Trash" throws away. A file can be called anything.
    let is_folder = name.iter().all(|word| has(FOLDER, word) || word.chars().all(|c| c.is_ascii_digit()));
    let is_file = one.label.trim().rsplit_once('.').is_some_and(|(_, end)| has(FILES, &end.to_lowercase()));
    // "Order 1057, delivered".
    let is_numbered = name.len() > 1 && name[0] == "order" && name[1].chars().all(|c| c.is_ascii_digit());
    let is_text = is_entry && (is_numbered || name.len() > TITLE && one.role != "tab" || is_folder || is_file);
    let is_harmless =
        |word: &str| HARMLESS.iter().any(|(own, with)| *own == word && name.iter().any(|other| has(with, other)));
    is_control(one) && (is_text || !name.iter().any(|word| is_risky(word) && !is_harmless(word)) && !records(&name))
}

/// "Start recording" does it, and "Recordings" shows them.
fn records(name: &[String]) -> bool {
    name.windows(2).any(|two| two[1] == "recording" && has(&["start", "begin", "new", "resume"], &two[0]))
}

/// What sounds as if it did harm, and does none together with one of the others.
#[rustfmt::skip]
const HARMLESS: &[(&str, &[&str])] = &[
    ("clear", &["formatting", "format", "filter", "filters", "search", "selection"]),
    ("format", &["as", "painter", "cells", "clear", "text", "number", "options", "menu", "paint"]),
    ("close", &["panel", "sidebar", "menu", "search", "preview", "pane", "popup", "drawer"]),
    ("exit", &["full", "fullscreen"]), ("reset", &["zoom", "view"]), ("replace", &["find"]),
    ("order", &["sort", "z", "ascending", "descending", "history", "details", "track", "find"]), ("update", &["windows", "software", "history"]),
    ("post", &["save", "saved"]), ("log", &["activity", "change", "audit", "event", "error", "history", "food", "training", "sleep"]),
    ("move", &["up", "down", "left", "right", "forward", "backward", "front"]), ("book", &["address", "recipe", "guest", "audio"]),
    ("continue", &["watching", "reading", "listening"]), ("block", &["quote", "code", "text"]), ("call", &["history", "recent", "missed"]),
    ("remove", &["filter", "filters", "formatting", "background"]), ("return", &["label", "policy"]),
    ("print", &["label", "preview", "layout"]),
];

const FOLDER: &[&str] =
    &["trash", "bin", "recycle", "spam", "junk", "deleted", "items", "messages", "mail", "email", "recently", "unread"];
#[rustfmt::skip]
const FILES: &[&str] = &[
    "pdf", "doc", "docx", "odt", "txt", "md", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "key", "pages", "numbers", "jpg", "jpeg", "png",
    "gif", "svg", "psd", "ai", "mp3", "wav", "m4a", "mp4", "mov", "zip", "html",
];

/// It sends, buys, deletes, ends or agrees to something. The same words as those of the eye (`app/core/src/risky.rs`).
fn is_risky(word: &str) -> bool {
    has(RISKY, word) || ["send", "delet", "purchas", "unsubscrib"].iter().any(|begin| word.starts_with(begin))
}

#[rustfmt::skip]
const RISKY: &[&str] = &[
    "post", "publish", "submit", "tweet", "share", "invite", "deploy", "merge", "upload", "call", "buy", "pay", "checkout", "order",
    "subscribe", "transfer", "withdraw", "donate", "book", "remove", "erase", "trash", "bin", "discard", "clear", "reset", "format",
    "revoke", "deactivate", "overwrite", "replace", "uninstall", "eject", "close", "quit", "exit", "end", "leave", "stop", "abort",
    "cancel", "terminate", "kill", "interrupt", "restart", "logout", "signout", "block", "unfriend", "unfollow", "ban", "sign",
    "confirm", "approve", "authorize", "accept", "agree", "allow", "grant", "install", "update", "ok", "okay", "yes", "continue",
    "proceed", "done", "finish", "apply", "return", "spam", "report", "hang", "shut", "log", "reserve", "follow", "join",
    "move", "print", "record",
];

/// The words of a name, without "(m)" and without how many there are: "Inbox, 12 unread".
fn bare(label: &str) -> Vec<String> {
    let (mut text, mut depth) = (String::new(), 0);
    for letter in label.chars() {
        depth += i32::from(letter == '(') - i32::from(letter == ')');
        if depth == 0 && letter != ')' {
            text.push(letter);
        }
    }
    let mut all = plain(&text);
    if let Some(at) = all.iter().rposition(|word| has(&["unread", "new"], word)).filter(|&at| at > 1)
        && all[at - 1].chars().all(|c| c.is_ascii_digit())
        && at + 2 >= all.len()
    {
        all.truncate(at - 1);
    }
    all
}

/// The name as it is told: one line, and not a long one.
pub fn shown(label: &str) -> String {
    let words: Vec<&str> = label.split_whitespace().collect();
    let name = words.join(" ");
    if name.chars().count() > 60 { name.chars().take(58).chain(['…']).collect() } else { name }
}

const NUMBERS: [&str; 13] =
    ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];

fn is_number(word: &str) -> bool {
    has(&NUMBERS, word) || word.chars().all(|c| c.is_ascii_digit())
}

/// "Settings", "setting" and "five" as they can be compared.
fn short(word: &str) -> String {
    if let Some(at) = NUMBERS.iter().position(|number| *number == word) {
        return at.to_string();
    }
    let mut short = if word == "knives" { "knife" } else { word }.to_string();
    for end in ["ings", "ing", "ies", "ed", "es", "s", "ly"] {
        if short.len() >= end.len() + 3 && short.ends_with(end) && !short.ends_with("ss") {
            short.truncate(short.len() - end.len());
            if end == "ies" {
                short.push('y');
            }
            break;
        }
    }
    if short.len() > 4 && short.ends_with('e') {
        short.pop();
    }
    let twice = short.as_bytes().windows(2).last().is_some_and(|two| two[0] == two[1] && !b"sl".contains(&two[0]));
    if short.len() > 3 && twice && short.is_ascii() {
        short.pop();
    }
    short
}

fn is_same(a: &str, b: &str) -> bool {
    static SHORT: LazyLock<Vec<Vec<String>>> =
        LazyLock::new(|| SAME.iter().map(|same| same.iter().map(|word| short(word)).collect()).collect());
    let has_both = |same: &Vec<String>| same.iter().any(|word| word == a) && same.iter().any(|word| word == b);
    is_alike(a, b) || SHORT.iter().any(has_both)
}

fn is_alike(a: &str, b: &str) -> bool {
    let begins = |a: &str, b: &str| a.chars().count() >= 5 && b.starts_with(a);
    a == b || begins(a, b) || begins(b, a)
}
