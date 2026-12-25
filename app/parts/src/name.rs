//! Its name, the way people say it and the way that is heard.

const NAMES: [&[&str]; 5] = [&["eyeline"], &["eye", "line"], &["eyelines"], &["iline"], &["i", "line"]];
/// Heard a little wrong, which counts only where one calls somebody: "Hey island, scroll down".
const MISHEARD: [&[&str]; 10] = [
    &["island"],
    &["highline"],
    &["high", "line"],
    &["my", "line"],
    &["airline"],
    &["ireland"],
    &["eyelid"],
    &["eyeliner"],
    &["online"],
    &["islands"],
];
const GREETINGS: [&str; 9] = ["hey", "hi", "hello", "okay", "ok", "yo", "a", "and", "so"];

/// Eyeline is called by its name, also when that was heard a little wrong at the beginning: "Hey island, ...".
pub fn calls_by_name(text: &str) -> bool {
    after_name(text).is_some()
}

/// What is said after or around the name, in small words. None when it is not called.
pub fn after_name(text: &str) -> Option<Vec<String>> {
    let mut said = words(text);
    let starts =
        |said: &[String], name: &[&str]| said.len() >= name.len() && said.iter().zip(name).all(|(a, b)| a == b);
    for name in NAMES {
        if let Some(at) = (0..said.len()).find(|at| starts(&said[*at..], name)) {
            said.drain(at..at + name.len());
            return Some(said);
        }
    }
    let greeting = said.iter().take_while(|word| GREETINGS.contains(&word.as_str())).count();
    let greeted = &said[greeting..];
    // Alone, without a greeting, it is only a word.
    let name = MISHEARD.iter().find(|name| starts(greeted, name) && (greeting > 0 || greeted.len() > name.len()))?;
    said.drain(greeting..greeting + name.len());
    Some(said)
}

fn words(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace('’', "'");
    let words = text.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|word| !word.is_empty());
    words.map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_when_it_is_called() {
        for (text, rest) in [
            ("Eyeline, scroll down.", "scroll down"),
            ("Scroll down, Eyeline, please.", "scroll down please"),
            ("Hey eye line!", "hey"),
            ("Hey island, don’t listen.", "hey don't listen"),
            ("Airline, open the folder.", "open the folder"),
            ("Okay, my line.", "okay"),
        ] {
            assert_eq!(after_name(text).map(|rest| rest.join(" ")).as_deref(), Some(rest), "{text}");
        }
    }

    #[test]
    fn other_words_are_not_its_name() {
        for text in
            ["Island.", "He lives on an island.", "Book the airline.", "The line is busy.", "Hey, scroll down.", ""]
        {
            assert!(!calls_by_name(text), "{text}");
        }
    }
}
