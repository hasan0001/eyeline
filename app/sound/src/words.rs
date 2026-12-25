use crate::hints::Hints;
use crate::parakeet::{Files, Parakeet};
use crate::second_look::Known;
use std::path::PathBuf;

pub type Fault = Box<dyn std::error::Error>;

/// Turns the sound of one turn into words, on this computer. It hears all of it again each time, so a word can still become
/// better with those after it.
pub trait Reader: Send {
    /// Brings it into memory, if it is not there. Somebody begins to speak, or soon will.
    fn get_ready(&mut self) -> Result<(), Fault>;

    /// 16,000 samples a second.
    fn read(&mut self, samples: &[f32]) -> Result<Reading, Fault>;

    /// Names that may be said from now on, such as those of the apps on this computer.
    fn know(&mut self, _names: &[String]) {}

    /// Nobody has spoken for a long time: the memory is worth more to others.
    fn rest(&mut self) {}
}

/// The words of somebody who speaks, as far as they are understood.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub text: String,
    /// It is so short and unclear that it can be a bump against the microphone, which sounds a little like "please".
    pub is_unsure: bool,
}

impl From<&str> for Reading {
    fn from(text: &str) -> Self {
        Self { text: text.into(), is_unsure: false }
    }
}

/// What a model has written, and how sure it was of the pieces, from 0 to 1.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Written {
    pub text: String,
    pub certainty: f32,
}

/// The model that understands people best.
pub struct OwnEar {
    library: PathBuf,
    folder: PathBuf,
    hints: Hints,
    files: Option<Files>,
    model: Option<Parakeet>,
    /// What people call things here: the names that were given at the beginning, and those that came later.
    names: Vec<String>,
    apps: Vec<String>,
    /// The same as the model writes them, when it is there.
    known: Vec<Known>,
}

impl OwnEar {
    /// `library` is that of ONNX Runtime, and `folder` holds the files of the model.
    pub fn new(library: PathBuf, folder: PathBuf, names: &[String]) -> Self {
        Self {
            library,
            folder,
            hints: Hints::new(names),
            files: None,
            model: None,
            names: names.to_vec(),
            apps: Vec::new(),
            known: Vec::new(),
        }
    }

    fn model(&mut self) -> Result<&mut Parakeet, Fault> {
        if self.files.is_none() {
            self.files = Some(Files::open(&self.library, &self.folder)?);
        }
        if let (None, Some(files)) = (&self.model, &self.files) {
            let mut model = Parakeet::load(files, threads())?;
            // Listening to nothing for a moment brings all of it from the disk. Else the first sentence would wait for that.
            model.read(&[0.0; 16_000], &self.hints, &[])?;
            self.known = model.know(&[&*self.names, &*self.apps].concat());
            self.model = Some(model);
        }
        self.model.as_mut().ok_or_else(|| "the model is missing".into())
    }
}

/// More make it hardly quicker, and the apps in front need the others.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |all| (all.get() / 2).clamp(1, 4))
}

impl Reader for OwnEar {
    fn get_ready(&mut self) -> Result<(), Fault> {
        self.model().map(drop)
    }

    fn read(&mut self, samples: &[f32]) -> Result<Reading, Fault> {
        self.get_ready()?;
        let Some(model) = &mut self.model else { return Err("the model is missing".into()) };
        let written = model.read(&evened(samples), &self.hints, &self.known)?;
        let is_unsure = written.certainty < 0.6 && written.text.split(' ').count() < 3;
        Ok(Reading { text: written.text, is_unsure })
    }

    fn know(&mut self, names: &[String]) {
        self.apps = names.to_vec();
        if let Some(model) = &self.model {
            self.known = model.know(&[&*self.names, &*self.apps].concat());
        }
    }

    fn rest(&mut self) {
        self.model = None;
    }
}

/// As loud as somebody close to the microphone, with a little silence after it: the last word needs that.
fn evened(samples: &[f32]) -> Vec<f32> {
    let power = |piece: &[f32]| piece.iter().map(|sample| sample * sample).sum::<f32>() / piece.len() as f32;
    let mut powers: Vec<f32> = samples.chunks(crate::slicer::SIZE).map(power).collect();
    powers.sort_by(f32::total_cmp);
    let Some(speech) = powers.get(powers.len() * 4 / 5) else { return Vec::new() };
    let gain = (0.08 / (speech + 1e-10).sqrt()).clamp(0.3, 100.0);
    samples.iter().map(|sample| (sample * gain).tanh()).chain([0.0; 4_800]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_people_become_as_loud_as_others() {
        let speech = |volume: f32| (0..16_000).map(|i| volume * (i as f32 * 0.3).sin()).collect::<Vec<f32>>();
        let loudest = |samples: &[f32]| samples.iter().copied().fold(0.0, f32::max);
        let (quiet, loud) = (evened(&speech(0.004)), evened(&speech(0.25)));
        assert!((loudest(&quiet) - loudest(&loud)).abs() < 0.1 && loudest(&quiet) > 0.05);
        assert_eq!(quiet.len(), 16_000 + 4_800);
        assert!(evened(&[]).is_empty());
    }
}
