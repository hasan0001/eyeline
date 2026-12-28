//! Whether what was heard is the name of something. People say "in box", the button says "Inbox".

pub use parts::plain;

pub fn is_same(heard: &[impl AsRef<str>], name: &[impl AsRef<str>]) -> bool {
    !heard.is_empty() && joined(heard) == joined(name)
}

/// The same to the ear: "carla" and "Karla", "figman" and "Figma".
pub fn sounds_same(heard: &[impl AsRef<str>], name: &[impl AsRef<str>]) -> bool {
    let (a, b) = (sound(&joined(heard)), sound(&joined(name)));
    let shorter = a.len().min(b.len());
    // Many people hardly say an S at the end: "Open note".
    let only_an_s = |short: &[char], long: &[char]| long.split_last() == Some((&'s', short));
    shorter >= 4 && (a == b || only_an_s(&a, &b) || only_an_s(&b, &a) || (shorter >= 5 && is_one_slip(&a, &b)))
}

/// Two spellings of one word: "colour" and "kolour".
pub fn is_spelling(a: &str, b: &str) -> bool {
    a.chars().count() >= 4 && sound(a) == sound(b)
}

/// So alike that a person could mean one and be heard as the other: "File" and "Files", "Clip 1" and "Clip 2".
pub fn is_near(a: &[impl AsRef<str>], b: &[impl AsRef<str>]) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (joined(a).chars().collect(), joined(b).chars().collect());
    let letters = |all: &[char]| -> Vec<char> { all.iter().copied().filter(|c| !c.is_numeric()).collect() };
    a != b && (is_one_slip(&a, &b) || (a.len().min(b.len()) >= 3 && letters(&a) == letters(&b)))
}

fn joined(words: &[impl AsRef<str>]) -> String {
    words.iter().map(AsRef::as_ref).collect()
}

fn sound(text: &str) -> Vec<char> {
    let mut all: Vec<char> = Vec::new();
    for letter in text.replace("ph", "f").replace('x', "ks").replace('q', "k").chars() {
        let heard = match letter {
            'c' => 'k',
            'z' => 's',
            'y' => 'i',
            other => other,
        };
        if all.last() != Some(&heard) {
            all.push(heard);
        }
    }
    all
}

/// One letter added, left out or changed.
fn is_one_slip(a: &[char], b: &[char]) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if long.len() - short.len() > 1 || short == long {
        return false;
    }
    let start = short.iter().zip(long).take_while(|(a, b)| a == b).count();
    let rest = if short.len() == long.len() { start + 1 } else { start };
    short[rest..] == long[start + 1..]
}
