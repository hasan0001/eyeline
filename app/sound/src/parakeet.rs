use crate::hints::Hints;
use crate::mel::{Mel, PITCHES};
use crate::room::lock;
use crate::second_look::{Guess, Known, Word, fit, guesses};
use crate::words::{Fault, Written};
use memmap2::Mmap;
use ort::environment::Environment;
use ort::inputs;
use ort::session::Session;
use ort::session::builder::{GraphOptimizationLevel, SessionBuilder};
use ort::value::TensorRef;
use std::fs::File;
use std::path::Path;
use std::sync::Mutex;

/// Writes down up to 15 seconds of speech at once: NVIDIA's Parakeet, which Moondream has trained further, on the processor. It
/// hears a sentence as a whole, and that is what people with an accent need.
pub struct Parakeet {
    mel: Mel,
    encoder: Session,
    /// The part that knows how words go on, and the one that decides.
    decoder: Session,
    /// The pieces that words are made of. One that begins a word begins with a space.
    pieces: Vec<String>,
    /// Those that English can need. It knows 25 languages, and a strong accent can sound like another one.
    is_english: Vec<bool>,
}

/// So many samples it takes, 16,000 a second.
pub const LONGEST: usize = 240_000;

/// The numbers that one step of 0.08 seconds has, and those with which it remembers the words before.
const WIDTH: usize = 1024;
const MEMORY: [usize; 3] = [2, 1, 640];
/// The number of no piece.
const BLANK: usize = 8192;

const PARTS: [&str; 2] = ["encoder-model.int8", "decoder_joint-model.int8"];

/// The files of the model, and the runtime that works with them.
///
/// They stay part of this program's memory until it ends, but only as a picture of the disk: the system takes that memory back
/// whenever somebody else needs it. As they come from their makers (`.onnx`), the model needs a gigabyte of its own while it is
/// loaded. `lighten` turns them into the runtime's own form (`.ort`), which it uses where it lies, and then it needs 0.2.
pub struct Files {
    environment: Environment,
    parts: [&'static [u8]; 2],
    pieces: Vec<String>,
}

impl Files {
    /// `library` is that of ONNX Runtime.
    pub fn open(library: &Path, folder: &Path) -> Result<Self, Fault> {
        let environment = runtime(library)?;
        let known = std::fs::read_to_string(folder.join("vocab.txt"))?;
        let pieces: Vec<String> = known
            .lines()
            .filter_map(|line| line.rsplit_once(' '))
            .map(|(piece, _)| piece.replace('\u{2581}', " "))
            .take_while(|piece| piece != "<blk>")
            .collect();
        if pieces.is_empty() {
            return Err("vocab.txt holds no words".into());
        }
        let [encoder, decoder] = PARTS;
        Ok(Self { environment, parts: [picture(folder, encoder)?, picture(folder, decoder)?], pieces })
    }
}

/// ONNX Runtime, from this library. There can only be one in a program, so the first one that is opened stays.
pub(crate) fn runtime(library: &Path) -> Result<Environment, Fault> {
    static OPEN: Mutex<Option<Environment>> = Mutex::new(None);
    let mut open = lock(&OPEN);
    if open.is_none() {
        *open = Some(ort::init_from(library)?.build()?);
    }
    open.clone().ok_or_else(|| "the runtime is missing".into())
}

/// What lies in the light file, or else in the other one.
pub(crate) fn picture(folder: &Path, part: &str) -> Result<&'static [u8], Fault> {
    let light = folder.join(format!("{part}.ort"));
    let file = if light.exists() { light } else { folder.join(format!("{part}.onnx")) };
    let file = File::open(&file).map_err(|fault| format!("{}: {fault}", file.display()))?;
    // Nobody writes into the model while it is in use: it is replaced as a whole, under another name first.
    let bytes = unsafe { Mmap::map(&file)? };
    Ok(Box::leak(Box::new(bytes)))
}

/// Writes the light form of the model in `from` into `to`. It needs three gigabytes for a moment, so this is done once, when
/// Eyeline is packed or set up. The file fits every computer.
pub fn lighten(library: &Path, from: &Path, to: &Path) -> Result<(), Fault> {
    let environment = runtime(library)?;
    std::fs::create_dir_all(to)?;
    for part in PARTS {
        // Nobody finds half a file.
        let (begun, done) = (to.join(format!("{part}.part")), to.join(format!("{part}.ort")));
        drop(
            Session::builder(&environment)?
                .with_optimization_level(GraphOptimizationLevel::Level2)?
                .with_config_entry("session.save_model_format", "ORT")?
                .with_optimized_model_path(&begun)?
                .commit_from_file(from.join(format!("{part}.onnx")))?,
        );
        std::fs::rename(begun, done)?;
    }
    std::fs::copy(from.join("vocab.txt"), to.join("vocab.txt"))?;
    Ok(())
}

impl Parakeet {
    pub fn load(files: &Files, threads: usize) -> Result<Self, Fault> {
        let settings = || -> Result<SessionBuilder, Fault> {
            Ok(Session::builder(&files.environment)?
                .with_optimization_level(GraphOptimizationLevel::All)?
                .with_intra_threads(threads)?
                // Its threads would go on asking for work for a while after each sentence.
                .with_intra_op_spinning(false)?
                // Else it makes a second copy of the model for itself, to be a fifth faster.
                .with_prepacking(false)?
                // It works with the files where they lie. They stay there, see `Files`.
                .with_config_entry("session.use_ort_model_bytes_directly", "1")?
                .with_config_entry("session.use_ort_model_bytes_for_initializers", "1")?)
        };
        let [encoder, decoder] = files.parts;
        Ok(Self {
            mel: Mel::default(),
            encoder: settings()?.commit_from_memory(encoder)?,
            decoder: settings()?.commit_from_memory(decoder)?,
            is_english: files.pieces.iter().map(|piece| piece.is_ascii()).collect(),
            pieces: files.pieces.clone(),
        })
    }

    /// Names as `read` needs them.
    pub fn know(&self, names: &[String]) -> Vec<Known> {
        let vocabulary = self.pieces.iter().enumerate().map(|(i, piece)| (piece.as_str(), i)).collect();
        names.iter().filter_map(|name| Known::new(name, &vocabulary)).collect()
    }

    pub fn read(&mut self, samples: &[f32], hints: &Hints, names: &[Known]) -> Result<Written, Fault> {
        let (mel, length) = self.mel.of(&samples[..samples.len().min(LONGEST)]);
        if length == 0 {
            return Ok(Written::default());
        }
        let heard = self.encoder.run(inputs![
            "audio_signal" => TensorRef::from_array_view(([1, PITCHES, length], &*mel))?,
            "length" => TensorRef::from_array_view(([1], &[length as i64][..]))?,
        ])?;
        let (shape, heard) = heard["outputs"].try_extract_tensor::<f32>()?;
        if shape.len() != 3 || shape[1] != WIDTH as i64 {
            return Err(format!("the model gave {shape:?}").into());
        }
        let steps = heard.len() / WIDTH;
        // The numbers of one step lie apart from each other.
        let step = |at: usize| (0..WIDTH).map(|i| heard[i * steps + at]).collect::<Vec<f32>>();
        let (mut written, trace) = write(&mut self.decoder, &self.pieces, &self.is_english, steps, step, hints)?;
        let words = words(&trace, &self.pieces);
        let mut fitting: Vec<(f32, Guess)> = Vec::new();
        for guess in guesses(&written.text, &words, names) {
            let better = fits(&mut self.decoder, &trace, &words, &guess, &names[guess.name], steps, step)?;
            if better > 0.0 {
                fitting.push((better, guess));
            }
        }
        // The best one gets its place first.
        fitting.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut taken: Vec<Guess> = Vec::new();
        for (_, guess) in fitting {
            if taken.iter().all(|other| guess.to < other.from || guess.from > other.to) {
                taken.push(guess);
            }
        }
        // From the end, so that the places before stay where they are.
        taken.sort_by_key(|guess| std::cmp::Reverse(guess.from));
        for guess in taken {
            written.text.replace_range(words[guess.from].begin..words[guess.to].end, &names[guess.name].text);
        }
        Ok(written)
    }
}

/// A piece that has been written: at which step, and for the first of a word also what the model remembered then.
struct Trace {
    piece: usize,
    at: usize,
    before: Option<(usize, [Vec<f32>; 2])>,
}

/// The words without the marks after them.
fn words(trace: &[Trace], pieces: &[String]) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    // The text begins with a space that nobody sees.
    let mut at = 0;
    for (i, step) in trace.iter().enumerate() {
        let piece = &pieces[step.piece];
        let begin = at + (piece.len() - piece.trim_start().len());
        at += piece.len();
        if !piece.contains(char::is_alphanumeric) {
            continue;
        }
        match words.last_mut().filter(|_| step.before.is_none()) {
            Some(word) => (word.end, word.last) = (at, i),
            None => words.push(Word { begin, end: at, first: i, last: i }),
        }
    }
    let hidden = trace.first().map_or(0, |step| pieces[step.piece].len() - pieces[step.piece].trim_start().len());
    for word in &mut words {
        (word.begin, word.end) = (word.begin.saturating_sub(hidden), word.end.saturating_sub(hidden));
    }
    words
}

/// How well the name fits there. Above zero it could have been said.
fn fits(
    decoder: &mut Session,
    trace: &[Trace],
    words: &[Word],
    guess: &Guess,
    name: &Known,
    steps: usize,
    step: impl Fn(usize) -> Vec<f32>,
) -> Result<f32, Fault> {
    let (first, last) = (words[guess.from].first, words[guess.to].last);
    let Some((before, memory)) = &trace[first].before else { return Ok(f32::NEG_INFINITY) };
    let from = trace[first].at;
    let to = trace.get(last + 1).map_or(steps, |next| next.at).max(from + 1);
    let mut heard = vec![0.0; WIDTH * (to - from)];
    for at in from..to {
        step(at).into_iter().enumerate().for_each(|(i, number)| heard[i * (to - from) + at - from] = number);
    }
    let mut ask = |pieces: &[usize]| -> Result<f32, Fault> {
        let targets: Vec<i32> = [before].into_iter().chain(pieces).map(|piece| *piece as i32).collect();
        let answer = decoder.run(inputs![
            "encoder_outputs" => TensorRef::from_array_view(([1, WIDTH, to - from], &*heard))?,
            "targets" => TensorRef::from_array_view(([1, targets.len()], &*targets))?,
            "target_length" => TensorRef::from_array_view(([1], &[targets.len() as i32][..]))?,
            "input_states_1" => TensorRef::from_array_view((MEMORY, &*memory[0]))?,
            "input_states_2" => TensorRef::from_array_view((MEMORY, &*memory[1]))?,
        ])?;
        let (shape, scores) = answer["outputs"].try_extract_tensor::<f32>()?;
        let width = shape.last().map_or(0, |width| *width as usize);
        Ok(if width > BLANK { fit(scores, width, BLANK, pieces) } else { f32::NEG_INFINITY })
    };
    let said: Vec<usize> = trace[first..=last].iter().map(|step| step.piece).collect();
    let (said, meant) = (ask(&said)?, ask(&name.pieces)?);
    Ok(meant - said + guess.may_be_worse(name))
}

/// Goes through the sound in steps of 0.08 seconds. At each one the model says what the next piece is, or that there is none,
/// and how many steps it takes.
fn write(
    decoder: &mut Session,
    pieces: &[String],
    is_english: &[bool],
    steps: usize,
    step: impl Fn(usize) -> Vec<f32>,
    hints: &Hints,
) -> Result<(Written, Vec<Trace>), Fault> {
    let blank = pieces.len();
    let mut trace = Vec::new();
    let mut memory = [vec![0.0_f32; MEMORY.iter().product()], vec![0.0; MEMORY.iter().product()]];
    let (mut last, mut text, mut certainties) = (blank, String::new(), Vec::new());
    let (mut at, mut written) = (0, 0);
    while at < steps {
        let heard = step(at);
        let choice = decoder.run(inputs![
            "encoder_outputs" => TensorRef::from_array_view(([1, WIDTH, 1], &*heard))?,
            "targets" => TensorRef::from_array_view(([1, 1], &[last as i32][..]))?,
            "target_length" => TensorRef::from_array_view(([1], &[1_i32][..]))?,
            "input_states_1" => TensorRef::from_array_view((MEMORY, &*memory[0]))?,
            "input_states_2" => TensorRef::from_array_view((MEMORY, &*memory[1]))?,
        ])?;
        let (_, scores) = choice["outputs"].try_extract_tensor::<f32>()?;
        let Some((scores, lengths)) = scores.split_at_checked(blank + 1) else {
            return Err("the model does not fit to its words".into());
        };
        let mut length = highest(lengths);
        let (piece, certainty) = best(scores, pieces, is_english, &text, hints);
        if piece == blank {
            at += length.max(1);
            written = 0;
            continue;
        }
        // It wanted to pass over the piece that a hint has brought.
        if highest(scores) == blank {
            length = length.min(1);
        }
        let before = pieces[piece].starts_with(' ').then(|| (last, memory.clone()));
        trace.push(Trace { piece, at, before });
        text += &pieces[piece];
        certainties.push(certainty);
        last = piece;
        for (memory, name) in memory.iter_mut().zip(["output_states_1", "output_states_2"]) {
            memory.copy_from_slice(choice[name].try_extract_tensor::<f32>()?.1);
        }
        written = if length == 0 { written + 1 } else { 0 };
        if written > 5 {
            (length, written) = (1, 0);
        }
        at += length;
    }
    let certainty = certainties.iter().sum::<f32>() / certainties.len().max(1) as f32;
    Ok((Written { text: text.trim().to_owned(), certainty }, trace))
}

/// The likeliest piece of an English word, or none, with a little help from the hints, and how sure the model was of it.
fn best(scores: &[f32], pieces: &[String], is_english: &[bool], after: &str, hints: &Hints) -> (usize, f32) {
    let blank = pieces.len();
    let top = scores[highest(scores)];
    let allowed = |piece: &usize| *piece == blank || is_english[*piece];
    let leader = (0..=blank).filter(allowed).map(|piece| scores[piece]).fold(f32::NEG_INFINITY, f32::max);
    let (mut best, mut most) = (blank, f32::NEG_INFINITY);
    // No hint can help those that are further behind.
    for piece in (0..=blank).filter(|piece| scores[*piece] >= leader - Hints::MOST).filter(allowed) {
        let score = scores[piece] + if piece == blank { 0.0 } else { hints.bonus(&pieces[piece], after) };
        if score > most {
            (best, most) = (piece, score);
        }
    }
    let all: f32 = scores.iter().map(|score| (score - top).exp()).sum();
    (best, (scores[best] - top).exp() / all)
}

fn highest(scores: &[f32]) -> usize {
    scores.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |(i, _)| i)
}
