//! A tiny model that knows what people mean when they do not say what is written on a button: "make the letters fat" is "Bold". It
//! reads the sentence together with each control and says how well they fit. It has 22 million numbers of one byte each, runs in this
//! program within some hundredths of a second, and sends nothing anywhere. How it was made stands in `small/README.md`.

pub mod reader;

use super::named::{self, Named};
use super::words::Word;
use crate::hub::lock;
use crate::quiet::elements::Window;
use reader::Reader;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MODEL: &[u8] = include_bytes!("small/model.bin");
const MAGIC: &[u8; 8] = b"EYELINE1";
/// So many pieces of a sentence and of a control count.
const SENTENCE: usize = 36;
const CONTROL: usize = 44;
/// So many threads share the controls.
const AT_ONCE: usize = 4;
/// So many controls each of them reads together. More would be a little quicker, and take more memory on a full screen.
const PORTION: usize = 8;

struct Table {
    /// Row by row: `rows` times `width`.
    numbers: Vec<f32>,
    width: usize,
    added: Vec<f32>,
}

struct Norm {
    times: Vec<f32>,
    added: Vec<f32>,
}

struct Layer {
    asks: Table,
    keys: Table,
    values: Table,
    out: Table,
    wide: Table,
    narrow: Table,
    first: Norm,
    second: Norm,
}

/// What each word means. Only a few rows are needed at a time, so they stay where they are in the program.
struct Meanings {
    numbers: &'static [u8],
    scales: Vec<f32>,
}

pub struct Small {
    words: HashMap<&'static str, u32>,
    meanings: Meanings,
    places: Vec<f32>,
    parts: Vec<f32>,
    begin: Norm,
    layers: Vec<Layer>,
    /// What counts how much in the end, and what is added.
    head: (Vec<f32>, f32),
    width: usize,
    heads: usize,
    /// Cuts an order into its steps.
    reader: Option<Reader>,
}

/// Reads the file from front to back.
struct Bytes(&'static [u8]);

impl Bytes {
    fn take(&mut self, count: usize) -> Option<&'static [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn count(&mut self) -> Option<usize> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?) as usize)
    }

    fn floats(&mut self, count: usize) -> Option<Vec<f32>> {
        let bytes = self.take(count.checked_mul(4)?)?;
        Some(bytes.as_chunks::<4>().0.iter().map(|four| f32::from_le_bytes(*four)).collect())
    }

    fn table(&mut self, rows: usize, width: usize) -> Option<Table> {
        let scales = self.floats(rows)?;
        let bytes = self.take(rows * width)?;
        let mut numbers = Vec::with_capacity(rows * width);
        for (row, scale) in bytes.chunks_exact(width).zip(&scales) {
            numbers.extend(row.iter().map(|&byte| f32::from(byte as i8) * scale));
        }
        Some(Table { numbers, width, added: self.floats(rows)? })
    }

    fn norm(&mut self, width: usize) -> Option<Norm> {
        Some(Norm { times: self.floats(width)?, added: self.floats(width)? })
    }

    fn layer(&mut self, width: usize, wide: usize) -> Option<Layer> {
        Some(Layer {
            asks: self.table(width, width)?,
            keys: self.table(width, width)?,
            values: self.table(width, width)?,
            out: self.table(width, width)?,
            wide: self.table(wide, width)?,
            narrow: self.table(width, wide)?,
            first: self.norm(width)?,
            second: self.norm(width)?,
        })
    }
}

impl Small {
    /// None when the file is not one.
    pub fn read(file: &'static [u8]) -> Option<Small> {
        let mut file = Bytes(file);
        if file.take(8)? != MAGIC {
            return None;
        }
        let [layers, width, wide, heads, places, letters] = [0; 6].map(|_| file.count());
        let (layers, width, wide, heads, places) = (layers?, width?, wide?, heads?, places?);
        let words = std::str::from_utf8(file.take(letters?)?).ok()?;
        let words: HashMap<&str, u32> = words.lines().zip(0..).collect();
        let scales = file.floats(words.len())?;
        let numbers = file.take(words.len() * width)?;
        let mut small = Small {
            meanings: Meanings { numbers, scales },
            places: file.floats(places * width)?,
            parts: file.floats(2 * width)?,
            begin: file.norm(width)?,
            layers: (0..layers).map(|_| file.layer(width, wide)).collect::<Option<_>>()?,
            head: (file.floats(4 * width + 1)?, file.floats(1)?[0]),
            words,
            width,
            heads,
            reader: None,
        };
        if !file.0.is_empty() || places < SENTENCE + CONTROL + 3 {
            return None;
        }
        small.reader = Reader::read(&small);
        Some(small)
    }

    /// How sure it is of each of these controls, together with "none of them" at most 1.
    pub fn fits(&self, sentence: &str, controls: &[String]) -> Vec<f32> {
        if controls.is_empty() {
            return Vec::new();
        }
        let said = self.pieces(sentence, SENTENCE);
        let names: Vec<Vec<u32>> = controls.iter().map(|name| self.pieces(name, CONTROL)).collect();
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let each = names.len().div_ceil(AT_ONCE.min(cores));
        let scores: Vec<f32> = std::thread::scope(|scope| {
            let (first, rest) = names.split_at(each);
            let in_portions = |some: &[Vec<u32>]| -> Vec<f32> {
                some.chunks(PORTION).flat_map(|portion| self.scores(&said, portion)).collect()
            };
            let others: Vec<_> = rest.chunks(each).map(|some| scope.spawn(move || in_portions(some))).collect();
            let mut all = in_portions(first);
            // Whoever has failed is as unlikely as can be, and does not bring down the others.
            let lost = |some: &[Vec<u32>]| vec![f32::NEG_INFINITY; some.len()];
            for (other, some) in others.into_iter().zip(rest.chunks(each)) {
                all.extend(other.join().unwrap_or_else(|_| lost(some)));
            }
            all
        });
        let most = scores.iter().copied().fold(0.0, f32::max);
        // "None of them" has the score 0.
        let sum: f32 = scores.iter().map(|score| (score - most).exp()).sum::<f32>() + (-most).exp();
        scores.iter().map(|score| (score - most).exp() / sum).collect()
    }

    /// All texts lie one below the other in one table, since a few large ones are reckoned much quicker than many small ones.
    fn scores(&self, said: &[u32], names: &[Vec<u32>]) -> Vec<f32> {
        let (begins, ends, width) = (self.mark("[CLS]"), self.mark("[SEP]"), self.width);
        let long = |name: &Vec<u32>| (said.len() + name.len() + 3) * width;
        let mut text = Vec::with_capacity(names.iter().map(long).sum());
        for name in names {
            let first = std::iter::once(begins).chain(said.iter().copied()).chain([ends]).map(|piece| (piece, 0));
            let second = name.iter().copied().chain([ends]).map(|piece| (piece, 1));
            for (at, (piece, part)) in first.chain(second).enumerate() {
                self.lay(&mut text, at, piece, part);
            }
        }
        self.begin.apply(&mut text);
        let ends: Vec<usize> = names.iter().map(long).collect();
        for layer in &self.layers {
            layer.apply(&mut text, &ends, width, self.heads);
        }
        let mut rest = text.as_slice();
        ends.iter().map(|&end| self.judge(rest.split_off(..end).unwrap_or_default(), said.len() + 2)).collect()
    }

    fn mark(&self, mark: &str) -> u32 {
        self.words.get(mark).copied().unwrap_or_default()
    }

    /// One more row: what a piece means, at this place, in the first or the second part.
    fn lay(&self, text: &mut Vec<f32>, at: usize, piece: u32, part: usize) {
        let (piece, width) = (piece as usize, self.width);
        let (scale, meaning) = (self.meanings.scales[piece], &self.meanings.numbers[piece * width..][..width]);
        let (place, part) = (&self.places[at * width..][..width], &self.parts[part * width..][..width]);
        text.extend(meaning.iter().zip(place).zip(part).map(|((&m, p), t)| f32::from(m as i8) * scale + p + t));
    }

    /// The sentence takes so many rows, and the control the others.
    fn judge(&self, text: &[f32], said: usize) -> f32 {
        let width = self.width;
        let (sentence, control) = text.split_at(said * width);
        let (sentence, control) = (middle(sentence, width), middle(control, width));
        let long = |text: &[f32]| product(text, text).sqrt();
        let near = product(&sentence, &control) / (long(&sentence) * long(&control)).max(1e-6);
        let same = sentence.iter().zip(&control).map(|(a, b)| a * b);
        let apart = sentence.iter().zip(&control).map(|(a, b)| (a - b).abs());
        let all =
            text[..width].iter().copied().chain(same).chain(apart).chain(control.iter().copied()).chain([10.0 * near]);
        all.zip(&self.head.0).map(|(number, counts)| number * counts).sum::<f32>() + self.head.1
    }

    /// The pieces of the words that it knows, as they were cut for BERT, in small letters and without accents.
    fn pieces(&self, text: &str, most: usize) -> Vec<u32> {
        let unknown = self.mark("[UNK]");
        let mut pieces = Vec::new();
        for word in cut(text) {
            let (mut rest, mut found, mut begins) = (word.as_str(), Vec::new(), true);
            while !rest.is_empty() {
                let ends = rest.char_indices().map(|(at, letter)| at + letter.len_utf8()).rev();
                let known = |end: usize| {
                    let piece = if begins { rest[..end].to_string() } else { format!("##{}", &rest[..end]) };
                    self.words.get(piece.as_str()).map(|&piece| (piece, end))
                };
                let Some((piece, end)) = ends.into_iter().find_map(known) else {
                    found = vec![unknown];
                    break;
                };
                found.push(piece);
                (rest, begins) = (&rest[end..], false);
            }
            pieces.extend(found);
            if pieces.len() >= most {
                break;
            }
        }
        pieces.truncate(most);
        pieces
    }
}

/// Into words and signs.
fn cut(text: &str) -> Vec<String> {
    let (mut words, mut word) = (Vec::new(), String::new());
    for letter in text.chars().flat_map(char::to_lowercase).filter_map(bare) {
        let is_sign = !letter.is_alphanumeric() || ('\u{4e00}'..='\u{9fff}').contains(&letter);
        if is_sign && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        if !is_sign {
            word.push(letter);
        } else if !letter.is_whitespace() && !letter.is_control() {
            words.push(letter.to_string());
        }
    }
    words.push(word);
    words.retain(|word| !word.is_empty());
    words
}

/// The letter without its accent. None for an accent that stands alone.
fn bare(letter: char) -> Option<char> {
    const WITH: &str = "àáâãäåāăąçćčďđèéêëēęěìíîïīłñńňòóôõöōőřśšșťțùúûüūůűýÿźżž";
    const WITHOUT: &str = "aaaaaaaaacccddeeeeeeeiiiiilnnnooooooorsssttuuuuuuuyyzzz";
    if ('\u{300}'..='\u{36f}').contains(&letter) {
        return None;
    }
    if letter.is_ascii() || matches!(letter, 'đ' | 'ł') {
        return Some(letter);
    }
    Some(WITH.chars().zip(WITHOUT.chars()).find(|(with, _)| *with == letter).map_or(letter, |(_, without)| without))
}

impl Table {
    /// Each row of `text` with each row of this table.
    fn apply(&self, text: &[f32]) -> Vec<f32> {
        let (rows, count) = (self.numbers.len() / self.width, text.len() / self.width);
        let mut out = vec![0.0; count * rows];
        multiply(text, &self.numbers, self.width, &mut out, rows);
        out.chunks_exact_mut(rows).for_each(|row| row.iter_mut().zip(&self.added).for_each(|(out, more)| *out += more));
        out
    }
}

impl Norm {
    fn apply(&self, text: &mut [f32]) {
        for row in text.chunks_exact_mut(self.times.len()) {
            let middle = row.iter().sum::<f32>() / row.len() as f32;
            let spread = row.iter().map(|number| (number - middle).powi(2)).sum::<f32>() / row.len() as f32;
            let scale = 1.0 / (spread + 1e-12).sqrt();
            let each = row.iter_mut().zip(self.times.iter().zip(&self.added));
            each.for_each(|(number, (times, more))| *number = (*number - middle) * scale * times + more);
        }
    }
}

impl Layer {
    /// `lengths`: what each text takes of the table. The pieces of one see only each other.
    fn apply(&self, text: &mut [f32], lengths: &[usize], width: usize, heads: usize) {
        // Each table is given back as soon as nobody needs it.
        let seen = {
            let (asks, keys, values) = (self.asks.apply(text), self.keys.apply(text), self.values.apply(text));
            let (mut seen, mut from) = (vec![0.0; text.len()], 0);
            for &length in lengths {
                let all = from..from + length;
                look(&asks[all.clone()], &keys[all.clone()], &values[all.clone()], &mut seen[all], width, heads);
                from += length;
            }
            seen
        };
        add(text, &self.out.apply(&seen));
        drop(seen);
        self.first.apply(text);
        let mut wide = self.wide.apply(text);
        wide.iter_mut().for_each(|number| *number = bend(*number));
        add(text, &self.narrow.apply(&wide));
        self.second.apply(text);
    }
}

/// Each piece of a text takes from the others what it asks for.
fn look(asks: &[f32], keys: &[f32], values: &[f32], seen: &mut [f32], width: usize, heads: usize) {
    let (count, each) = (asks.len() / width, width / heads);
    let (mut weights, scale) = (vec![0.0; count], 1.0 / (each as f32).sqrt());
    for head in (0..width).step_by(each) {
        let part = |row: usize| row * width + head..row * width + head + each;
        for row in 0..count {
            for (other, weight) in weights.iter_mut().enumerate() {
                *weight = product(&asks[part(row)], &keys[part(other)]) * scale;
            }
            let most = weights.iter().copied().fold(f32::MIN, f32::max);
            weights.iter_mut().for_each(|weight| *weight = exp(*weight - most));
            let sum: f32 = weights.iter().sum();
            let out = &mut seen[part(row)];
            for (other, weight) in weights.iter().enumerate() {
                let share = weight / sum;
                out.iter_mut().zip(&values[part(other)]).for_each(|(out, value)| *out += share * value);
            }
        }
    }
}

/// The middle of all pieces of a text.
fn middle(text: &[f32], width: usize) -> Vec<f32> {
    let mut sum = vec![0.0; width];
    text.chunks_exact(width).for_each(|row| add(&mut sum, row));
    let count = (text.len() / width) as f32;
    sum.iter_mut().for_each(|number| *number /= count);
    sum
}

fn add(text: &mut [f32], more: &[f32]) {
    text.iter_mut().zip(more).for_each(|(number, more)| *number += more);
}

/// All numbers of one times those of the other, in eight sums that the processor can do at once.
fn product(a: &[f32], b: &[f32]) -> f32 {
    let (a, b) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    let mut sums = [0.0; 8];
    for (a, b) in a.0.iter().zip(b.0) {
        sums.iter_mut().zip(a.iter().zip(b)).for_each(|(sum, (a, b))| *sum += a * b);
    }
    sums.iter().sum::<f32>() + a.1.iter().zip(b.1).map(|(a, b)| a * b).sum::<f32>()
}

/// e to the power of a number that is not above 0, exact to six digits. Unlike the one of the system, the processor can do several at
/// once: it is 2 to a whole number, times a short series for the rest.
fn exp(x: f32) -> f32 {
    // Added to a small number, it leaves only the whole part of it.
    const WHOLE: f32 = 12_582_912.0;
    let x = x.max(-87.0);
    let whole = (x * std::f32::consts::LOG2_E + WHOLE) - WHOLE;
    let rest = (x - whole * 0.693_145_75) - whole * 1.428_606_8e-6;
    let last = 0.041_666_668 + rest * (0.008_333_334 + rest * 0.001_388_888_9);
    let series = 1.0 + rest * (1.0 + rest * (0.5 + rest * (0.166_666_67 + rest * last)));
    series * f32::from_bits(((whole as i32 + 127) << 23) as u32)
}

/// GELU, with the error function as Abramowitz and Stegun give it in 7.1.26.
fn bend(x: f32) -> f32 {
    let z = x.abs() * std::f32::consts::FRAC_1_SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * z);
    let sum = t * (0.254_829_6 + t * (-0.284_496_74 + t * (1.421_413_8 + t * (-1.453_152 + t * 1.061_405_4))));
    let erf = 1.0 - sum * exp(-z * z);
    0.5 * x * (1.0 + erf.copysign(x))
}

/// `out` gets each row of `a` times each row of `b`, all of them `width` long.
#[cfg(target_os = "macos")]
fn multiply(a: &[f32], b: &[f32], width: usize, out: &mut [f32], rows: usize) {
    #[link(name = "Accelerate", kind = "framework")]
    unsafe extern "C" {
        #[rustfmt::skip]
        fn cblas_sgemm(
            order: i32,
            turn_a: i32,
            turn_b: i32,
            m: i32,
            n: i32,
            k: i32,
            times: f32,
            a: *const f32,
            step_a: i32,
            b: *const f32,
            step_b: i32,
            before: f32,
            c: *mut f32,
            step_c: i32,
        );
    }
    const BY_ROWS: i32 = 101;
    const AS_IT_IS: i32 = 111;
    const TURNED: i32 = 112;
    let count = a.len() / width;
    assert!(a.len() == count * width && b.len() == rows * width && out.len() == count * rows);
    let (m, n, k) = (count as i32, rows as i32, width as i32);
    // SAFETY: the three tables are as long as has just been checked.
    unsafe {
        cblas_sgemm(BY_ROWS, AS_IT_IS, TURNED, m, n, k, 1.0, a.as_ptr(), k, b.as_ptr(), k, 0.0, out.as_mut_ptr(), n)
    }
}

#[cfg(not(target_os = "macos"))]
fn multiply(a: &[f32], b: &[f32], width: usize, out: &mut [f32], rows: usize) {
    let count = a.len() / width;
    assert!(a.len() == count * width && b.len() == rows * width && out.len() == count * rows);
    let (out, a, b) = (out.as_mut_ptr(), a.as_ptr(), b.as_ptr());
    let (next, wide, alone) = (rows as isize, width as isize, gemm::Parallelism::None);
    // SAFETY: the three tables are as long as has just been checked.
    unsafe {
        gemm::gemm(
            count, rows, width, out, 1, next, false, a, 1, wide, b, wide, 1, 0.0, 1.0, false, false, false, alone,
        )
    }
}

/// The model, as long as somebody needs it. It takes 60 MB, and is read again within a blink.
#[derive(Clone, Default)]
pub struct Kept(Arc<Mutex<Option<Used>>>);

/// With when it was used last.
type Used = (Arc<Small>, Instant);

/// So long after the last sentence it is forgotten.
const RESTS: Duration = Duration::from_secs(300);
/// So sure it has to be to press something by itself. Of 1,280 everyday sentences for screens that it had never seen, it carried out
/// 291 of 896 orders at this, and pressed something else 11 times. The rest goes to the AI.
const SURE: f32 = 0.9;
/// So sure it has to be when nobody waits for the end of the sentence.
pub const CLEAR: f32 = 0.97;
/// So sure it has to be of another one to outvote the control that has all their words in its name.
const RATHER: f32 = 0.6;
/// A control that has all their words in its name needs less.
const LIKELY: f32 = 0.02;
/// The most controls that it reads for one sentence.
const MOST: usize = 160;

impl Kept {
    fn get(&self) -> Option<Arc<Small>> {
        let mut kept = lock(&self.0);
        if let Some((small, used)) = &mut *kept {
            *used = Instant::now();
            return Some(small.clone());
        }
        let small = Arc::new(Small::read(MODEL)?);
        *kept = Some((small.clone(), Instant::now()));
        let all = Arc::downgrade(&self.0);
        let watch = move || {
            while let Some(kept) = all.upgrade() {
                let mut kept = lock(&kept);
                let Some(left) = kept.as_ref().map(|(_, used)| RESTS.saturating_sub(used.elapsed())) else { break };
                if left.is_zero() {
                    *kept = None;
                    break;
                }
                drop(kept);
                std::thread::sleep(left);
            }
        };
        let _ = std::thread::Builder::new().name("eyeline small".into()).spawn(watch);
        Some(small)
    }

    /// The control that does what they say, if that is certain and it may be pressed, and how sure the model is of it, if it was asked.
    /// `named`: the one that has their words in it.
    pub fn fit(
        &self,
        text: &str,
        words: &[Word],
        window: &Window,
        named: Option<Named>,
    ) -> Option<(usize, Option<f32>)> {
        let named = match named {
            Some(Named { at, is_certain: true }) => return Some((at, None)),
            named => named.map(|named| named.at),
        };
        // A single word can be anything that somebody says in the room.
        if words.len() < 2 {
            return None;
        }
        let Some(all) = self.guess(text, window) else { return named.map(|at| (at, None)) };
        let &(best, sure) = all.first()?;
        let fits = |at: usize| all.iter().find(|one| one.0 == at).map_or(0.0, |one| one.1);
        // The words alone can deceive: "a picture for this contact" is not "Contacts".
        if let Some(at) = named.filter(|&at| at == best || sure < RATHER) {
            return (fits(at) >= LIKELY).then_some((at, Some(fits(at))));
        }
        (sure >= SURE && named::may_press(words, &window.elements, best)).then_some((best, Some(sure)))
    }

    /// How well what they say fits these controls, each compared with the others.
    pub fn among(&self, text: &str, window: &Window, some: &[usize]) -> Option<Vec<f32>> {
        let names: Vec<String> = some.iter().map(|&at| named_in(window, at)).collect();
        (!some.is_empty() && some.len() <= MOST).then(|| self.get().map(|small| small.fits(text, &names)))?
    }

    /// How sure it is of each control, the likeliest first.
    pub fn guess(&self, text: &str, window: &Window) -> Option<Vec<(usize, f32)>> {
        let all = &window.elements;
        let meant: Vec<usize> = (0..all.len()).filter(|&at| named::can_be_meant(&all[at])).collect();
        if meant.is_empty() || meant.len() > MOST {
            return None;
        }
        let names: Vec<String> = meant.iter().map(|&at| named_in(window, at)).collect();
        let sure = self.get()?.fits(text, &names);
        let mut fits: Vec<(usize, f32)> = meant.into_iter().zip(sure).collect();
        fits.sort_by(|a, b| b.1.total_cmp(&a.1));
        Some(fits)
    }
}

/// A control as the model has learnt to read them.
fn named_in(window: &Window, at: usize) -> String {
    let place = if window.title.trim().is_empty() { &window.app } else { &window.title };
    let place: String = place.chars().take(40).collect();
    let label: String = window.elements[at].label.chars().take(140).collect();
    format!("{label} , {} , {place}", window.elements[at].role)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quick_power_is_as_good_as_the_one_of_the_system() {
        for step in 0..=8700 {
            let x = -0.01 * step as f32;
            assert!((exp(x) - x.exp()).abs() <= x.exp() * 3e-6 + 1e-37, "{x}: {} and {}", exp(x), x.exp());
        }
        assert!(exp(-1000.0) < 1e-37 && exp(0.0) == 1.0);
    }

    #[test]
    fn the_curve_goes_through_the_known_points() {
        for (x, y) in [(0.0, 0.0), (1.0, 0.841_344_7), (-1.0, -0.158_655_3), (3.0, 2.995_950_2), (-6.0, -5.9e-9)] {
            assert!((bend(x) - y).abs() < 2e-6, "{x}: {}", bend(x));
        }
    }
}
