//! Cuts a spoken order into its steps: "okay so open Slack and write see you at ten in the box" is an order to open something, and one to
//! write "see you at ten". It knows the words from the tiny model, has layers of its own, and marks each word.

use super::{Bytes, Kept, Small, Table};
use std::ops::Range;

const MODEL: &[u8] = include_bytes!("reader.bin");
const MAGIC: &[u8; 8] = b"EYELREAD";
/// So many pieces it reads at most, with the marks at both ends. Of a longer sentence it says nothing.
const MOST: usize = 96;
/// So sure it has to be of every word of a step.
const SURE: f32 = 0.6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Something is opened, pressed, scrolled or switched.
    Does,
    /// Words of the speaker are typed as they are.
    Types,
    /// It takes thought or knowledge.
    Asks,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Step {
    pub kind: Kind,
    /// Its words, in bytes of the text.
    pub said: Range<usize>,
    /// Those of them that are to be typed.
    pub typed: Option<Range<usize>>,
    pub is_sure: bool,
}

/// The order in which the model gives its marks.
#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Talk,
    Begins(Kind),
    GoesOn,
    Typed,
}

const MARKS: [Mark; 6] = [
    Mark::Talk,
    Mark::Begins(Kind::Does),
    Mark::Begins(Kind::Types),
    Mark::Begins(Kind::Asks),
    Mark::GoesOn,
    Mark::Typed,
];

pub struct Reader {
    /// Its layers as they lie in the file. Unpacked they would take 40 MB, so each is unpacked only while it is needed.
    layers: &'static [u8],
    count: usize,
    wide: usize,
    out: Table,
}

impl Reader {
    /// None when the file is not one that belongs to this model.
    pub fn read(small: &Small) -> Option<Reader> {
        let mut file = Bytes(MODEL);
        if file.take(8)? != MAGIC {
            return None;
        }
        let (count, width) = (file.count()?, file.count()?);
        if width != small.width || count > small.layers.len() {
            return None;
        }
        let (wide, layers) = (small.layers.first()?.wide.numbers.len() / width, file.0);
        for _ in 0..count {
            file.layer(width, wide)?;
        }
        let reader = Reader { layers, count, wide, out: file.table(MARKS.len(), width)? };
        file.0.is_empty().then_some(reader)
    }

    /// The steps in the order in which they are said. None when the sentence is too long.
    pub fn steps(&self, small: &Small, text: &str) -> Option<Vec<Step>> {
        let words = words(text);
        let (mut pieces, mut begins) = (vec![small.mark("[CLS]")], Vec::new());
        for word in &words {
            begins.push(pieces.len());
            let of_word = small.pieces(&text[word.clone()], MOST);
            pieces.extend(if of_word.is_empty() { vec![small.mark("[UNK]")] } else { of_word });
        }
        pieces.push(small.mark("[SEP]"));
        if words.is_empty() || pieces.len() > MOST {
            return None;
        }
        let mut rows = Vec::with_capacity(pieces.len() * small.width);
        pieces.iter().enumerate().for_each(|(at, &piece)| small.lay(&mut rows, at, piece, 0));
        small.begin.apply(&mut rows);
        let length = [rows.len()];
        let below = &small.layers[..small.layers.len() - self.count];
        below.iter().for_each(|layer| layer.apply(&mut rows, &length, small.width, small.heads));
        let mut file = Bytes(self.layers);
        for _ in 0..self.count {
            file.layer(small.width, self.wide)?.apply(&mut rows, &length, small.width, small.heads);
        }
        let scores = self.out.apply(&rows);
        let marks = begins.iter().map(|&at| likeliest(&scores[at * MARKS.len()..][..MARKS.len()]));
        Some(together(text, &words, marks))
    }
}

/// The mark with the highest score, and how sure that is.
fn likeliest(scores: &[f32]) -> (Mark, f32) {
    let (at, most) = scores.iter().copied().enumerate().fold((0, f32::MIN), |a, b| if b.1 > a.1 { b } else { a });
    (MARKS[at], 1.0 / scores.iter().map(|score| (score - most).exp()).sum::<f32>())
}

fn together(text: &str, words: &[Range<usize>], marks: impl Iterator<Item = (Mark, f32)>) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    // Talk ends a step, and what goes on behind it belongs to nothing.
    let mut is_open = false;
    // How sure it is that the words before a step are only talk counts for that step too.
    let mut before = true;
    for (word, (mark, sure)) in words.iter().zip(marks) {
        let is_sign = text[word.clone()].chars().all(|letter| !letter.is_alphanumeric());
        let is_sure = sure >= SURE || is_sign;
        match mark {
            Mark::Talk => (is_open, before) = (is_open && is_sign, before && is_sure),
            Mark::Begins(kind) => {
                steps.push(Step { kind, said: word.clone(), typed: None, is_sure: is_sure && before });
                (is_open, before) = (true, true);
            }
            // A sign at its end is none of its words.
            Mark::GoesOn if is_sign => {}
            Mark::GoesOn | Mark::Typed => {
                let Some(step) = steps.last_mut().filter(|_| is_open) else {
                    before = false;
                    continue;
                };
                step.is_sure &= is_sure;
                step.said.end = word.end;
                if mark == Mark::Typed {
                    let typed = step.typed.get_or_insert(word.clone());
                    typed.end = word.end;
                }
            }
        }
    }
    // Without a beginning, or without words to type, it has not understood them.
    for step in &mut steps {
        step.is_sure &= (step.kind == Kind::Types) == step.typed.is_some();
    }
    steps
}

/// The words as it has learnt them: letters and digits, also around an apostrophe, and every sign alone.
fn words(text: &str) -> Vec<Range<usize>> {
    let letters: Vec<(usize, char)> = text.char_indices().collect();
    let end = |at: usize| letters.get(at).map_or(text.len(), |&(byte, _)| byte);
    let is_letter = |at: usize| letters.get(at).is_some_and(|&(_, letter)| letter.is_alphanumeric());
    let (mut words, mut at) = (Vec::new(), 0);
    while at < letters.len() {
        let from = at;
        at += 1;
        if letters[from].1.is_whitespace() {
            continue;
        }
        while is_letter(from)
            && (is_letter(at) || matches!(letters.get(at), Some((_, '\'' | '’'))) && is_letter(at + 1))
        {
            at += 1;
        }
        words.push(end(from)..end(at));
    }
    words
}

impl Kept {
    /// How a sentence is made up. None when it is too long or cannot be read.
    pub fn steps(&self, text: &str) -> Option<Vec<Step>> {
        let small = self.get()?;
        small.reader.as_ref()?.steps(&small, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_cut_as_it_has_learnt_them() {
        let text = "I'm late, open «Ádám_2» 10:30!";
        let all: Vec<&str> = words(text).into_iter().map(|word| &text[word]).collect();
        assert_eq!(all, ["I'm", "late", ",", "open", "«", "Ádám", "_", "2", "»", "10", ":", "30", "!"]);
        assert_eq!(words("rock 'n' roll").len(), 5);
        assert!(words("  ").is_empty());
    }

    #[test]
    fn marks_become_steps() {
        let text = "okay open Slack, and write see you in the box please";
        let kinds = [
            Mark::Talk,
            Mark::Begins(Kind::Does),
            Mark::GoesOn,
            Mark::Talk,
            Mark::Talk,
            Mark::Begins(Kind::Types),
            Mark::Typed,
            Mark::Typed,
            Mark::GoesOn,
            Mark::GoesOn,
            Mark::GoesOn,
            Mark::Talk,
        ];
        let steps = together(text, &words(text), kinds.into_iter().map(|mark| (mark, 0.9)));
        let said: Vec<(Kind, &str, Option<&str>, bool)> = steps
            .iter()
            .map(|step| {
                (step.kind, &text[step.said.clone()], step.typed.clone().map(|typed| &text[typed]), step.is_sure)
            })
            .collect();
        let writes = (Kind::Types, "write see you in the box", Some("see you"), true);
        assert_eq!(said, [(Kind::Does, "open Slack", None, true), writes]);
        // It is not sure of one word, and what is typed is missing.
        let steps = together("open it", &words("open it"), [(MARKS[1], 0.9), (MARKS[4], 0.4)].into_iter());
        assert!(!steps[0].is_sure);
        assert!(!together("write it", &words("write it"), [(MARKS[2], 0.9), (MARKS[4], 0.9)].into_iter())[0].is_sure);
    }

    #[test]
    fn it_belongs_to_the_model_in_this_program() {
        let steps = |text: &str| Kept::default().steps(text).unwrap();
        let said = |text: &'static str| -> Vec<(Kind, String)> {
            steps(text).into_iter().map(|step| (step.kind, text[step.said].to_string())).collect()
        };
        assert_eq!(
            said("open Slack and then click on the design channel"),
            [(Kind::Does, "open Slack".into()), (Kind::Does, "click on the design channel".into())]
        );
        let text = "okay so can you search for red running shoes please";
        let [step] = &steps(text)[..] else { panic!("{:?}", steps(text)) };
        assert_eq!((step.kind, &text[step.typed.clone().unwrap()]), (Kind::Types, "red running shoes"));
        assert_eq!(steps("what does this mail want from me")[0].kind, Kind::Asks);
        assert!(Kept::default().steps(&"open it and ".repeat(40)).is_none());
    }
}
