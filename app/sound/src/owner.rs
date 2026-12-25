use crate::first::FirstVoice;
use crate::live::LiveVoice;
use crate::slicer::SIZE;
use crate::whose::{Whose, even, is_here};
use crate::words::Fault;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Tells how much somebody sounds like the owner.
pub trait KnowsVoice: Send {
    /// From -1 to 1. Nothing when it cannot say.
    fn likeness(&mut self, samples: &[f32]) -> Option<f32>;

    /// Whether anybody's voice has been learnt.
    fn knows(&self) -> bool {
        true
    }

    /// This is the speech of a sentence that was for Eyeline, while no voice has been learnt. True when that has shown whose
    /// Eyeline it is.
    fn meet(&mut self, _speech: &[f32]) -> bool {
        false
    }

    /// A sentence is over that was the owner's, or somebody else's.
    fn sentence_ended(&mut self, _is_owners: bool) {}

    /// Nobody has spoken for a long time: the memory is worth more to others.
    fn rest(&mut self) {}
}

/// Knows the owner's voice among others, or finds out whose it is. The numbers that describe it stay in a file on this
/// computer.
pub struct Owner {
    library: PathBuf,
    model: PathBuf,
    /// Where the voice is kept.
    file: PathBuf,
    voice: Option<Vec<f32>>,
    /// Until it has one.
    first: FirstVoice,
    live: LiveVoice,
    learns_along: bool,
    whose: Option<Whose>,
}

/// So many samples are looked at together while a voice is learnt: 1.5 seconds. Half of that is the least.
const PIECE: usize = 24_000;
/// So many pieces are the least that a voice can be learnt from.
const FEWEST: usize = 5;

/// Most orders are short: "Scroll down." has 0.7 seconds of speech. Less than 0.5 say too little about a voice, and of a long
/// sentence the first three are enough.
const LEAST: usize = 8_000;
pub const ENOUGH: usize = 48_000;

impl Owner {
    /// Knows the voice in the file `voice`, and also how the owner sounds when they speak: it learns that along and keeps it
    /// beside the file. If there is none, it finds out whose Eyeline this is. Nothing when there is no model. `library` and
    /// `model` are those that `Whose::open` takes.
    pub fn open(library: &Path, model: &Path, voice: &Path) -> Option<Self> {
        if !is_here(model) {
            return None;
        }
        let known = std::fs::read_to_string(voice).ok().and_then(|text| read(&text));
        let looks = std::fs::read_to_string(beside(voice)).ok().filter(|_| known.is_some());
        Some(Self {
            library: library.to_owned(),
            model: model.to_owned(),
            file: voice.to_owned(),
            voice: known,
            first: FirstVoice::default(),
            live: LiveVoice::new(looks.map(|text| read_all(&text)).unwrap_or_default()),
            learns_along: true,
            whose: None,
        })
    }

    /// Only the voice in this file, and nothing is learnt. Nothing when nobody's voice is there.
    pub fn find(library: &Path, model: &Path, voice: &Path) -> Option<Self> {
        let owner = Self::open(library, model, voice).filter(Self::knows)?;
        Some(Self { live: LiveVoice::default(), learns_along: false, ..owner })
    }

    fn look(&mut self, samples: &[f32]) -> Option<Vec<f32>> {
        if self.whose.is_none() {
            self.whose = Whose::open(&self.library, &self.model).ok();
        }
        self.whose.as_mut()?.look(samples).ok()
    }
}

/// "my-voice.json" has "my-voice-live.json" beside it.
fn beside(voice: &Path) -> PathBuf {
    voice.with_file_name(format!("{}-live.json", voice.file_stem().unwrap_or_default().to_string_lossy()))
}

impl KnowsVoice for Owner {
    fn likeness(&mut self, samples: &[f32]) -> Option<f32> {
        let heard = self.look(samples)?;
        let likeness = like(&heard, self.voice.as_ref()?);
        Some(if self.learns_along { self.live.see(heard, likeness) } else { likeness })
    }

    fn knows(&self) -> bool {
        self.voice.is_some()
    }

    fn meet(&mut self, speech: &[f32]) -> bool {
        if self.knows() || speech.len() < LEAST {
            return false;
        }
        let look = self.look(&speech[..speech.len().min(ENOUGH)]);
        let Some(voice) = look.and_then(|look| self.first.hear(look)) else { return false };
        // Without a place for it, it knows that only until it ends.
        let _ = keep_voice(&voice, &self.file);
        self.voice = Some(voice);
        true
    }

    fn sentence_ended(&mut self, is_owners: bool) {
        if self.live.sentence_ended(is_owners) {
            let looks: Vec<String> = self.live.looks.iter().map(|look| write(look)).collect();
            let _ = keep(&format!("[{}]", looks.join(",")), &beside(&self.file));
        }
    }

    fn rest(&mut self) {
        self.whose = None;
    }
}

/// What has been learnt, and from how many pieces of how many.
#[derive(Clone, Debug, PartialEq)]
pub struct Learnt {
    pub voice: Vec<f32>,
    pub kept: usize,
    pub of: usize,
}

impl Learnt {
    /// Writes it into the file `to`, for this user only.
    pub fn keep(&self, to: &Path) -> Result<(), Fault> {
        Ok(keep_voice(&self.voice, to)?)
    }
}

fn keep_voice(voice: &[f32], to: &Path) -> std::io::Result<()> {
    keep(&write(voice), to)?;
    // What was learnt along may have been another person.
    let _ = std::fs::remove_file(beside(to));
    Ok(())
}

fn keep(text: &str, to: &Path) -> std::io::Result<()> {
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // Nobody finds half a file, and nobody else can read it at any moment.
    let begun = to.with_extension("part");
    let _ = std::fs::remove_file(&begun);
    private(&begun)?.write_all(text.as_bytes())?;
    std::fs::rename(begun, to)
}

/// Learns a voice from recordings of it, 16,000 samples a second. What does not sound like the others is left out: somebody else
/// in the room. `look` is that of `Whose`.
pub fn learn(sounds: &[Vec<f32>], mut look: impl FnMut(&[f32]) -> Result<Vec<f32>, Fault>) -> Result<Learnt, Fault> {
    let mut looks = Vec::new();
    for sound in sounds {
        for piece in speech(sound).chunks(PIECE).filter(|piece| piece.len() >= PIECE / 2) {
            looks.push(look(piece)?);
        }
    }
    // The one that is likest to all others is the owner for sure.
    let close = |voice: &Vec<f32>| looks.iter().map(|other| like(voice, other)).sum::<f32>();
    let middle = looks.iter().max_by(|a, b| close(a).total_cmp(&close(b)));
    let Some(mut voice) = middle.filter(|_| looks.len() >= FEWEST).cloned() else {
        return Err("That was not enough speech to learn a voice from.".into());
    };
    let mut kept = 0;
    for limit in [0.3, 0.4, 0.4] {
        let same: Vec<&Vec<f32>> = looks.iter().filter(|look| like(look, &voice) >= limit).collect();
        kept = same.len();
        voice = even((0..voice.len()).map(|i| same.iter().map(|look| look[i]).sum()).collect());
    }
    if kept < FEWEST {
        return Err("These recordings do not sound like one person.".into());
    }
    Ok(Learnt { voice, kept, of: looks.len() })
}

/// Without the pauses.
pub fn speech(sound: &[f32]) -> Vec<f32> {
    let power = |piece: &[f32]| piece.iter().map(|sample| sample * sample).sum::<f32>();
    let pieces = sound.as_chunks::<SIZE>().0;
    let mut powers: Vec<f32> = pieces.iter().map(|piece| power(piece)).collect();
    powers.sort_by(f32::total_cmp);
    // One piece in ten may be a bump.
    let Some(loud) = powers.len().checked_sub(powers.len() / 10 + 1).map(|at| powers[at]) else { return Vec::new() };
    pieces.iter().filter(|piece| power(*piece) > loud * 0.03).flatten().copied().collect()
}

pub fn like(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// The numbers as a list in JSON, as the Mac's eye writes them.
fn write(voice: &[f32]) -> String {
    format!("[{}]", voice.iter().map(f32::to_string).collect::<Vec<_>>().join(","))
}

fn read(text: &str) -> Option<Vec<f32>> {
    let inside = text.trim().strip_prefix('[')?.strip_suffix(']')?;
    let numbers: Vec<f32> = inside.split(',').map(|number| number.trim().parse().ok()).collect::<Option<_>>()?;
    (numbers.len() == 256 && numbers.iter().all(|number| number.is_finite())).then_some(numbers)
}

/// A list of such lists. What is spoiled is left out.
fn read_all(text: &str) -> Vec<Vec<f32>> {
    let inside = text.trim().trim_start_matches('[');
    inside
        .split_inclusive(']')
        .filter_map(|part| read(&format!("[{}", part.trim_start_matches(['[', ',', ' ', '\n']))))
        .collect()
}

#[cfg(unix)]
fn private(file: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(file)
}

/// On Windows the folder of a user is closed to others.
#[cfg(not(unix))]
fn private(file: &Path) -> std::io::Result<File> {
    File::create_new(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Somebody whose voice points into a direction of its own, and a little into another one each time.
    fn sound(who: usize, piece: usize) -> Vec<f32> {
        let mut samples = vec![0.2; PIECE];
        (samples[0], samples[1]) = (who as f32 / 100.0, piece as f32 / 100.0);
        samples
    }

    fn look(samples: &[f32]) -> Result<Vec<f32>, Fault> {
        let mut voice = vec![0.0; 256];
        voice[(samples[0] * 100.0).round() as usize] = 1.0;
        voice[100 + (samples[1] * 100.0).round() as usize] = 0.8;
        Ok(even(voice))
    }

    #[test]
    fn learns_the_one_who_speaks_most_and_leaves_others_out() {
        let sounds: Vec<Vec<f32>> = (0..8).map(|i| sound(1, i)).chain((0..3).map(|i| sound(2, i + 20))).collect();
        let learnt = learn(&sounds, look).unwrap();
        assert_eq!((learnt.kept, learnt.of), (8, 11));
        assert!(learnt.voice[1] > 0.9 && learnt.voice[2] == 0.0);
    }

    #[test]
    fn says_when_it_cannot_learn() {
        let few = learn(&[sound(1, 0), sound(1, 1)], look).unwrap_err().to_string();
        assert!(few.contains("not enough speech"));
        let many: Vec<Vec<f32>> = (0..12).map(|i| sound(i, i)).collect();
        assert!(learn(&many, look).unwrap_err().to_string().contains("one person"));
        // Nor from silence, nor from nothing.
        assert!(learn(&[vec![0.0; 100_000]], look).is_err() && learn(&[], look).is_err());
    }

    #[test]
    fn pauses_are_no_speech() {
        let sound = [vec![0.2; 8_000], vec![0.001; 16_000], vec![0.2; 8_000]].concat();
        assert_eq!(speech(&sound), vec![0.2; 16_000]);
        assert!(speech(&[0.1; 100]).is_empty());
    }

    #[test]
    fn a_voice_is_kept_and_found_again() {
        let folder = std::env::temp_dir().join(format!("eyeline-owner-{}", std::process::id()));
        let file = folder.join("my-voice.json");
        let find = || Owner::find(Path::new(""), &folder, &file).and_then(|owner| owner.voice);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("round.ort"), "").unwrap();
        assert!(find().is_none());
        let learnt = Learnt { voice: even((0..256).map(|i| i as f32 - 100.0).collect()), kept: 9, of: 9 };
        learnt.keep(&file).unwrap();
        learnt.keep(&file).unwrap();
        assert_eq!(find(), Some(learnt.voice.clone()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // What it learns along lies beside it, and goes with a new voice.
        let mut owner = Owner::open(Path::new(""), &folder, &file).unwrap();
        for _ in 0..4 {
            owner.live.see(learnt.voice.clone(), 1.0);
        }
        owner.sentence_ended(true);
        let again = Owner::open(Path::new(""), &folder, &file).unwrap();
        assert_eq!(again.live.looks, vec![learnt.voice.clone(); 4]);
        learnt.keep(&file).unwrap();
        let anew = Owner::open(Path::new(""), &folder, &file).unwrap();
        assert!(anew.live.looks.is_empty());
        // Without the model it knows nobody, nor from a spoiled file.
        assert!(Owner::find(Path::new(""), Path::new(""), &file).is_none());
        std::fs::write(&file, "[1, 2, 3]").unwrap();
        assert!(find().is_none());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
