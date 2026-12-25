use crate::parakeet::picture;
use crate::words::Fault;
use eye_runtime::runtime;
use ort::inputs;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::TensorRef;
use sonora_fft::fft4g::Fft4g;
use std::f32::consts::PI;
use std::path::Path;

/// Hears whose voice it is. Two pieces of sound of the same person give nearly the same 256 numbers, whatever is said and
/// however loud it is. It is ResNet34 by the WeSpeaker project, changed by `round-voice.py` so that it costs only as much as the
/// piece is long. It gives nearly the same numbers as `VoiceModel.swift` on the Mac, and a voice learnt there fits here.
pub struct Whose {
    network: Session,
    pitches: Pitches,
}

/// The network makes one moment out of eight, so a piece has a multiple of so many samples: 80 ms.
const GRAIN: usize = 8 * STEP;
/// So many samples it hears at once at the most, 16,000 a second. What is longer is heard in parts.
pub const LONGEST: usize = 32 * GRAIN;
/// A shorter piece is repeated until it has so many: 0.4 seconds.
const SHORTEST: usize = 5 * GRAIN;
/// The file with the network, as `.onnx` or in its light form as `.ort`.
const FILE: &str = "round";

impl Whose {
    /// `library` is that of ONNX Runtime. `folder` holds `round.ort`, see `lighten`.
    pub fn open(library: &Path, folder: &Path) -> Result<Self, Fault> {
        let network = Session::builder(&runtime(library)?)?
            .with_optimization_level(GraphOptimizationLevel::All)?
            // One is quick enough, and the apps in front need the others.
            .with_intra_threads(1)?
            .with_intra_op_spinning(false)?
            // It works with the file where it lies. It stays there, see `Files`.
            .with_config_entry("session.use_ort_model_bytes_directly", "1")?
            .with_config_entry("session.use_ort_model_bytes_for_initializers", "1")?
            .commit_from_memory(picture(folder, FILE)?)?;
        Ok(Self { network, pitches: Pitches::default() })
    }

    /// 256 numbers of length 1 for at least half a second of sound of any loudness.
    pub fn look(&mut self, samples: &[f32]) -> Result<Vec<f32>, Fault> {
        if samples.len() <= LONGEST {
            return self.hear(samples);
        }
        let parts = samples.len().div_ceil(LONGEST);
        let mut sum = vec![0.0; 256];
        for part in 0..parts {
            let start = (samples.len() - LONGEST) * part / (parts - 1);
            let voice = self.hear(&samples[start..start + LONGEST])?;
            sum.iter_mut().zip(voice).for_each(|(sum, number)| *sum += number);
        }
        Ok(even(sum))
    }

    fn hear(&mut self, samples: &[f32]) -> Result<Vec<f32>, Fault> {
        if samples.is_empty() {
            return Ok(vec![0.0; 256]);
        }
        let whole = samples.len() / GRAIN * GRAIN;
        let piece = if whole >= SHORTEST {
            samples[..whole].to_vec()
        } else {
            samples.iter().copied().cycle().take(SHORTEST).collect()
        };
        let (pitches, moments) = (self.pitches.of(&piece), piece.len() / STEP);
        let heard =
            self.network.run(inputs!["feats" => TensorRef::from_array_view(([1, moments, PITCHES], &*pitches))?])?;
        let (_, voice) = heard["embs"].try_extract_tensor::<f32>()?;
        if voice.len() != 256 || voice.iter().any(|number| !number.is_finite()) {
            return Err("the model for voices gave no voice".into());
        }
        Ok(even(voice.to_vec()))
    }
}

/// With the length 1.
pub fn even(voice: Vec<f32>) -> Vec<f32> {
    let length = voice.iter().map(|number| number * number).sum::<f32>().sqrt();
    if length > 0.0 { voice.into_iter().map(|number| number / length).collect() } else { voice }
}

/// Whether there is a network in this folder.
pub fn is_here(folder: &Path) -> bool {
    ["ort", "onnx"].iter().any(|form| folder.join(format!("{FILE}.{form}")).is_file())
}

/// Writes the light form of what `round-voice.py` has made of WeSpeaker's file into the folder `to`. This is done once, when Eyeline is packed or set up, and
/// fits every computer.
pub fn lighten(library: &Path, from: &Path, to: &Path) -> Result<(), Fault> {
    // WeSpeaker's own file would work too, but it does not know people as well from short pieces.
    if !std::fs::read(from)?.windows(ROUND.len()).any(|name| name == ROUND) {
        return Err("this network has not been through round-voice.py".into());
    }
    std::fs::create_dir_all(to)?;
    // Nobody finds half a file.
    let begun = to.join(format!("{FILE}.part"));
    drop(
        Session::builder(&runtime(library)?)?
            .with_optimization_level(GraphOptimizationLevel::Level2)?
            .with_config_entry("session.save_model_format", "ORT")?
            .with_optimized_model_path(&begun)?
            .commit_from_file(from)?,
    );
    std::fs::rename(begun, to.join(format!("{FILE}.ort")))?;
    std::fs::write(to.join("README.md"), README)?;
    Ok(())
}

/// A name that `round-voice.py` gives.
const ROUND: &[u8] = b"round_last";

const README: &str = "\
Whose voice it is: ResNet34 (large margin), trained on VoxCeleb by the WeSpeaker project. CC BY 4.0.

https://huggingface.co/Wespeaker/wespeaker-voxceleb-resnet34-LM
https://github.com/wenet-e2e/wespeaker

Changed for Eyeline: the end of a piece of sound lies beside its beginning in every layer, and it is in the format of
ONNX Runtime.
";

const PITCHES: usize = 80;
const RATE: f32 = 16_000.0;
const WINDOW: usize = 400;
const STEP: usize = 160;
const SIZE: usize = 512;

/// How loud 80 pitches are at each moment, as Kaldi measures it: the network has learned with that.
struct Pitches {
    transform: Fft4g,
    window: Vec<f32>,
    /// For each pitch the first frequency that belongs to it, and how much this one and the next ones count.
    filters: Vec<(usize, Vec<f32>)>,
}

impl Default for Pitches {
    fn default() -> Self {
        let window = (0..WINDOW).map(|i| 0.54 - 0.46 * (2.0 * PI * i as f32 / (WINDOW - 1) as f32).cos()).collect();
        Self { transform: Fft4g::new(SIZE), window, filters: filters() }
    }
}

impl Pitches {
    /// All pitches of the first moment, then those of the next, each with its mean taken away. The end of the sound lies beside
    /// its beginning.
    fn of(&self, samples: &[f32]) -> Vec<f32> {
        let mut all = Vec::with_capacity(samples.len() / STEP * PITCHES);
        let mut energies = [0.0; SIZE / 2];
        let round: Vec<f32> = samples.iter().chain(&samples[..WINDOW - STEP]).copied().collect();
        for moment in round.windows(WINDOW).step_by(STEP) {
            let mean = moment.iter().sum::<f32>() / WINDOW as f32;
            let mut piece = [0.0; SIZE];
            for (i, place) in piece[..WINDOW].iter_mut().enumerate() {
                let before = moment[i.saturating_sub(1)] - mean;
                // The numbers have been made with sound of 16 bits.
                *place = (moment[i] - mean - 0.97 * before) * self.window[i] * 32_768.0;
            }
            // Two numbers for each frequency. The highest one stands beside the lowest, and nobody needs it.
            self.transform.rdft(&mut piece);
            piece[1] = 0.0;
            for (energy, wave) in energies.iter_mut().zip(piece.as_chunks::<2>().0) {
                *energy = wave[0].powi(2) + wave[1].powi(2);
            }
            all.extend(self.filters.iter().map(|(first, weights)| {
                let energy: f32 = energies[*first..].iter().zip(weights).map(|(energy, weight)| energy * weight).sum();
                energy.max(f32::EPSILON).ln()
            }));
        }
        let moments = (all.len() / PITCHES).max(1) as f32;
        for pitch in 0..PITCHES {
            let mean = all.iter().skip(pitch).step_by(PITCHES).sum::<f32>() / moments;
            all.iter_mut().skip(pitch).step_by(PITCHES).for_each(|number| *number -= mean);
        }
        all
    }
}

/// Triangles that overlap by half, evenly spread over the pitches from 20 Hz on.
fn filters() -> Vec<(usize, Vec<f32>)> {
    let pitch = |hertz: f32| 1_127.0 * (1.0 + hertz / 700.0).ln();
    let low = pitch(20.0);
    let width = (pitch(RATE / 2.0) - low) / (PITCHES + 1) as f32;
    let weight = |i: usize, bin: usize| {
        let place = (pitch(bin as f32 * RATE / SIZE as f32) - low) / width - i as f32;
        place.min(2.0 - place).max(0.0)
    };
    (0..PITCHES)
        .map(|i| {
            let first = (0..SIZE / 2).find(|bin| weight(i, *bin) > 0.0).unwrap_or(0);
            (first, (first..SIZE / 2).map(|bin| weight(i, bin)).take_while(|weight| *weight > 0.0).collect())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mouth::{Mouth, Phonon, RATE as VOICE_RATE};
    use crate::slicer::Resampler;
    use eyeline_voice::orders::Orders;
    use std::path::PathBuf;

    fn tone(hertz: f32, volume: f32) -> Vec<f32> {
        // It comes and goes, or there would be nothing left of it without its mean.
        let sound = |i: usize| volume * (2.0 * PI * hertz * i as f32 / RATE).sin() * ((i / 8_000) % 2) as f32;
        (0..LONGEST).map(sound).collect()
    }

    #[test]
    fn a_higher_tone_is_a_higher_pitch_however_loud_it_is() {
        let pitches = Pitches::default();
        let highest = |hertz, volume| {
            let all = pitches.of(&tone(hertz, volume));
            assert_eq!(all.len(), LONGEST / STEP * PITCHES);
            // 0.6 seconds after the beginning, in the middle of the tone.
            let moment = &all[60 * PITCHES..61 * PITCHES];
            moment.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(pitch, _)| pitch)
        };
        assert!(highest(300.0, 0.3) < highest(1_000.0, 0.3) && highest(1_000.0, 0.3) < highest(4_000.0, 0.3));
        assert_eq!(highest(1_000.0, 0.3), highest(1_000.0, 0.003));
    }

    #[test]
    fn has_the_length_one() {
        assert_eq!(even(vec![3.0, 4.0]), [0.6, 0.8]);
        assert_eq!(even(vec![0.0, 0.0]), [0.0, 0.0]);
    }

    /// `EYELINE_SOUND` names the folder with everything in it, as in `with_models.rs`. The network lies in "who" there.
    #[test]
    #[ignore = "needs the models"]
    fn tells_two_people_apart() {
        let folder = PathBuf::from(std::env::var("EYELINE_SOUND").expect("EYELINE_SOUND has to name the folder"));
        let settings = crate::Settings::beside(&folder);
        let mut whose = Whose::open(&settings.runtime, &folder.join("who")).unwrap();
        let mut look = |speaker: &'static str, text: &str, volume: f32| {
            let (orders, mut sound) = (Orders::default(), Vec::new());
            orders.add(&format!("say 1 {text}"));
            let _ = Phonon { folder: settings.voice.clone(), speaker }.speak(&orders, &mut |_, samples| {
                sound.extend(samples.iter().map(|sample| sample * volume));
                if samples.is_empty() { Err("that is all".into()) } else { Ok(()) }
            });
            let voice = whose.look(&Resampler::new(VOICE_RATE, 16_000).feed(&sound)).unwrap();
            assert!((voice.iter().map(|number| number * number).sum::<f32>() - 1.0).abs() < 1e-3);
            voice
        };
        let like = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
        let miles = look("miles", "The folder is open now, and I found three pictures.", 1.0);
        let again = look("miles", "Tell Anna that I will be late.", 0.02);
        let harper = look("harper", "Tell Anna that I will be late.", 1.0);
        // Longer than it hears at once.
        let long = look(
            "miles",
            "First I open the letter, then I read it aloud, and when you like it I send it to all of them today.",
            1.0,
        );
        assert!(
            like(&miles, &again) > 0.5 && like(&miles, &long) > 0.5,
            "{} {}",
            like(&miles, &again),
            like(&miles, &long)
        );
        assert!(
            like(&miles, &harper) < 0.3 && like(&long, &harper) < 0.3,
            "{} {}",
            like(&miles, &harper),
            like(&long, &harper)
        );
    }
}
