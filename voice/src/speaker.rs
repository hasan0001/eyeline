use crate::Fault;
use ptts::checkpoint::{Checkpoint, ResolveOptions};
use ptts::preprocess::Lang;
use ptts::synth::{DeviceKind, Quant, Session, SpeechOptions, Synth};
use std::cell::Cell;
use std::path::Path;

pub const RATE: u32 = 24_000;

/// More threads make it no quicker, and the apps in front need the others.
const THREADS: usize = 3;

pub struct Speaker {
    session: Session,
    /// Grows with everything that is said: nobody says "Done." twice in exactly the same way.
    seed: Cell<u64>,
    _voice: Synth,
}

impl Speaker {
    /// `folder` holds the files of Phonon, and in `voices` the speakers.
    pub fn load(folder: &Path, speaker: &str) -> Result<Self, Fault> {
        xn::set_num_threads(THREADS);
        let checkpoint = Checkpoint::resolve(folder, ResolveOptions { quant: Quant::Q80, weights: None })?;
        let file = folder.join("voices").join(format!("{speaker}.safetensors"));
        let voice = checkpoint.builder(Lang::En).device(DeviceKind::Cpu).add_voice(speaker, file).build()?;
        if voice.sample_rate() != RATE {
            return Err(format!("the model speaks with {} samples a second, not {RATE}", voice.sample_rate()).into());
        }
        let session = voice.session_default(&SpeechOptions::default().voice(speaker))?;
        Ok(Self { session, seed: Cell::new(1), _voice: voice })
    }

    /// Gives the sound piece by piece, without the silence around it, until `take` wants no more. A text without words makes
    /// none.
    pub fn say(&self, text: &str, mut take: impl FnMut(&[f32]) -> bool) -> Result<(), Fault> {
        if !text.contains(char::is_alphanumeric) {
            return Ok(());
        }
        let mut edges = Edges::default();
        for samples in self.session.stream_seeded(text, self.seed.replace(self.seed.get() + 1))? {
            let sound = edges.add(&samples?);
            if !sound.is_empty() && !take(&sound) {
                return Ok(());
            }
        }
        take(edges.end());
        Ok(())
    }
}

/// Phonon puts a tenth of a second of silence before what it says, and nearly half a second behind it. Nobody should wait for
/// either.
#[derive(Default)]
struct Edges {
    has_begun: bool,
    /// Silence that belongs to the speech if more comes.
    held: Vec<f32>,
}

impl Edges {
    /// What is louder than this is no silence.
    const FLOOR: f32 = 0.0015;
    /// So many samples of the silence are left, so that nothing begins or ends with a crack.
    const LEFT: usize = RATE as usize / 50;

    /// The sound up to the last sample that can be heard.
    fn add(&mut self, samples: &[f32]) -> Vec<f32> {
        self.held.extend_from_slice(samples);
        let is_loud = |sample: &f32| sample.abs() > Self::FLOOR;
        let Some(last) = self.held.iter().rposition(is_loud) else { return Vec::new() };
        let first =
            if self.has_begun { 0 } else { self.held.iter().position(is_loud).unwrap_or(0).saturating_sub(Self::LEFT) };
        self.has_begun = true;
        self.held.drain(..=last).skip(first).collect()
    }

    /// The little that is left of the silence at the end.
    fn end(&self) -> &[f32] {
        if self.has_begun { &self.held[..self.held.len().min(Self::LEFT)] } else { &[] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_silence_around_the_speech_is_left_out_and_the_one_inside_stays() {
        let (loud, silent) = (|count| vec![0.5; count], |count| vec![0.0; count]);
        let mut edges = Edges::default();
        assert!(edges.add(&silent(3_000)).is_empty());
        assert_eq!(edges.add(&[silent(1_000), loud(100)].concat()), [silent(Edges::LEFT), loud(100)].concat());
        assert!(edges.add(&silent(5_000)).is_empty());
        assert_eq!(edges.add(&[loud(10), silent(4_000)].concat()), [silent(5_000), loud(10)].concat());
        assert_eq!(edges.end(), silent(Edges::LEFT));
    }

    #[test]
    fn silence_alone_is_nothing() {
        let mut edges = Edges::default();
        assert!(edges.add(&[0.0; 9_000]).is_empty() && edges.end().is_empty());
    }
}
