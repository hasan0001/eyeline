/// Writes names the way they are written. The recogniser knows "click up", not ClickUp.
pub struct Names(Vec<Name>);

struct Name {
    written: String,
    letters: Vec<char>,
    words: usize,
}

impl Names {
    pub fn new(names: &[String]) -> Self {
        let name = |name: &String| Name {
            written: name.clone(),
            letters: letters(name),
            words: name.split_whitespace().count(),
        };
        Self(names.iter().map(name).filter(|name| !name.letters.is_empty()).collect())
    }

    pub fn correct(&self, text: &str) -> String {
        let mut words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
        for name in &self.0 {
            // One word more, for a name heard in pieces: "click up", "da Vinci resolve".
            for size in [name.words + 1, name.words] {
                let mut start = 0;
                while start + size <= words.len() {
                    let heard = &words[start..start + size];
                    let ends_inside = heard[..size - 1].iter().any(|word| word.ends_with(['.', '?', '!', ',']));
                    if !ends_inside && matches(heard, &name.letters) {
                        let last = &heard[size - 1];
                        let mark = &last[last.trim_end_matches(|c: char| !c.is_alphanumeric()).len()..];
                        let written = format!("{}{mark}", name.written);
                        words.splice(start..start + size, [written]);
                    }
                    start += 1;
                }
            }
        }
        words.join(" ")
    }
}

/// The recogniser writes English, without accents. A name that has them is heard without: "Café" as "cafe".
fn letters(text: &str) -> Vec<char> {
    text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).map(without_accent).collect()
}

fn without_accent(letter: char) -> char {
    const ACCENTED: [(&str, char); 8] = [
        ("àáâãäåāăą", 'a'),
        ("çćč", 'c'),
        ("èéêëēėęě", 'e'),
        ("ìíîïīı", 'i'),
        ("ñńň", 'n'),
        ("òóôõöøōő", 'o'),
        ("ùúûüūůű", 'u'),
        ("śšş", 's'),
    ];
    ACCENTED.iter().find(|(accented, _)| accented.contains(letter)).map_or(letter, |(_, plain)| *plain)
}

/// The same letters, or for a long name nearly the same ("premier pro"), and no word too many.
fn matches(heard: &[String], name: &[char]) -> bool {
    let wrong = difference(&letters(&heard.concat()), name);
    if wrong > if name.len() < 8 { 0 } else { name.len() / 7 } {
        return false;
    }
    let is_worse = |fewer: &[String]| difference(&letters(&fewer.concat()), name) >= wrong;
    wrong == 0 || heard.len() == 1 || (is_worse(&heard[1..]) && is_worse(&heard[..heard.len() - 1]))
}

/// How many letters have to be added, left out or changed to get from one to the other.
pub fn difference(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, letter) in a.iter().enumerate() {
        let mut diagonal = std::mem::replace(&mut row[0], i + 1);
        for j in 0..b.len() {
            let cost = (row[j + 1] + 1).min(row[j] + 1).min(diagonal + usize::from(*letter != b[j]));
            diagonal = std::mem::replace(&mut row[j + 1], cost);
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Names {
        let names = [
            "Eyeline",
            "Claude",
            "Codex",
            "Antigravity",
            "After Effects",
            "DaVinci Resolve",
            "Premiere Pro",
            "ClickUp",
            "Café Noir",
            "",
        ];
        Names::new(&names.map(str::to_owned))
    }

    #[test]
    fn writes_names_their_way() {
        for (heard, written) in [
            ("Open after effects, and premier pro.", "Open After Effects, and Premiere Pro."),
            ("Check click up for the new task.", "Check ClickUp for the new task."),
            ("In da Vinci resolve, go to Fusion.", "In DaVinci Resolve, go to Fusion."),
            ("In DaVinci Resolve, go on.", "In DaVinci Resolve, go on."),
            ("Is anti-gravity better than codex?", "Is Antigravity better than Codex?"),
            ("Does the eye line work?", "Does the Eyeline work?"),
            ("Open cafe noir.", "Open Café Noir."),
        ] {
            assert_eq!(names().correct(heard), written);
        }
    }

    #[test]
    fn leaves_other_words_alone() {
        for text in [
            "The clouds are after the effect.",
            "Click. Up there it is.",
            "Claude's answer was good.",
            "Resolve this problem.",
            "",
        ] {
            assert_eq!(names().correct(text), text);
        }
    }
}
