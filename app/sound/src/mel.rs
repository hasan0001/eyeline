use sonora_fft::fft4g::Fft4g;
use std::f32::consts::PI;

/// How loud each of 128 pitches is, every 10 ms: what Parakeet gets instead of the sound itself. Computed exactly as NVIDIA
/// did when the model was trained.
pub struct Mel {
    transform: Fft4g,
    window: Vec<f32>,
    /// For each pitch the first frequency that belongs to it, and how much this one and the next ones count.
    filters: Vec<(usize, Vec<f32>)>,
}

pub const PITCHES: usize = 128;

const RATE: f32 = 16_000.0;
const HOP: usize = 160;
const WINDOW: usize = 400;
const SIZE: usize = 512;
const PRE_EMPHASIS: f32 = 0.97;

impl Default for Mel {
    fn default() -> Self {
        let mut window = vec![0.0; SIZE];
        for i in 0..WINDOW {
            window[(SIZE - WINDOW) / 2 + i] = 0.5 - 0.5 * (2.0 * PI * i as f32 / (WINDOW - 1) as f32).cos();
        }
        Self { transform: Fft4g::new(SIZE), window, filters: filters() }
    }
}

impl Mel {
    /// The numbers of the first pitch over time, then those of the next, and how many there are of each.
    pub fn of(&self, samples: &[f32]) -> (Vec<f32>, usize) {
        let steps = samples.len() / HOP;
        let mut all = vec![0.0; PITCHES * steps];
        let sharp = |i: usize| samples[i] - if i > 0 { PRE_EMPHASIS * samples[i - 1] } else { 0.0 };
        let mut piece = [0.0; SIZE];
        let mut energies = [0.0; SIZE / 2 + 1];
        for step in 0..steps {
            for (i, place) in piece.iter_mut().enumerate() {
                // The first window has its middle on the first sample.
                let at = (step * HOP + i).checked_sub(SIZE / 2).filter(|at| *at < samples.len());
                *place = at.map_or(0.0, |at| self.window[i] * sharp(at));
            }
            // Two numbers for each frequency, but the first two are the lowest and the highest one.
            self.transform.rdft(&mut piece);
            energies[0] = piece[0].powi(2);
            energies[SIZE / 2] = piece[1].powi(2);
            for (energy, wave) in energies[1..].iter_mut().zip(piece[2..].as_chunks::<2>().0) {
                *energy = wave[0].powi(2) + wave[1].powi(2);
            }
            for (pitch, (first, weights)) in self.filters.iter().enumerate() {
                let energy: f32 = energies[*first..].iter().zip(weights).map(|(energy, weight)| energy * weight).sum();
                all[pitch * steps + step] = (energy + 2.0_f32.powi(-24)).ln();
            }
        }
        if steps > 1 {
            all.chunks_mut(steps).for_each(even_out);
        }
        (all, steps)
    }
}

/// Around zero, and as far from it as every other pitch: then it does not matter how loud somebody is, nor what the microphone
/// does to the high notes.
fn even_out(values: &mut [f32]) {
    let count = values.len() as f32;
    let mean = values.iter().sum::<f32>() / count;
    let spread = (values.iter().map(|value| (value - mean).powi(2)).sum::<f32>() / (count - 1.0)).sqrt() + 1e-5;
    values.iter_mut().for_each(|value| *value = (*value - mean) / spread);
}

/// Triangles of the same area that overlap by half, evenly spread over the pitches that an ear can tell apart.
fn filters() -> Vec<(usize, Vec<f32>)> {
    let highest = mel(f64::from(RATE) / 2.0);
    let corners: Vec<f64> = (0..PITCHES + 2).map(|i| hertz(highest * i as f64 / (PITCHES + 1) as f64)).collect();
    let frequency = |bin: usize| bin as f64 * f64::from(RATE) / SIZE as f64;
    corners
        .windows(3)
        .map(|corner| {
            let weight = |bin: usize| {
                let up = (frequency(bin) - corner[0]) / (corner[1] - corner[0]);
                let down = (corner[2] - frequency(bin)) / (corner[2] - corner[1]);
                (up.min(down).max(0.0) * 2.0 / (corner[2] - corner[0])) as f32
            };
            let first = (0..=SIZE / 2).find(|bin| weight(*bin) > 0.0).unwrap_or(0);
            (first, (first..=SIZE / 2).map(weight).take_while(|weight| *weight > 0.0).collect())
        })
        .collect()
}

/// Straight up to 1000 Hz, and in even steps of the octave above.
fn mel(hertz: f64) -> f64 {
    if hertz < 1000.0 { hertz * 3.0 / 200.0 } else { 15.0 + (hertz / 1000.0).ln() * 27.0 / 6.4_f64.ln() }
}

fn hertz(mel: f64) -> f64 {
    if mel < 15.0 { mel * 200.0 / 3.0 } else { 1000.0 * ((mel - 15.0) * 6.4_f64.ln() / 27.0).exp() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hertz: f32, volume: f32) -> Vec<f32> {
        (0..16_000).map(|i| volume * (2.0 * PI * hertz * i as f32 / RATE).sin()).collect()
    }

    #[test]
    fn a_higher_tone_is_a_higher_pitch() {
        let mel = Mel::default();
        // Half a second of silence before the tone, so that there is something to compare it with.
        let loudest = |hertz| {
            let (all, steps) = mel.of(&[vec![0.0; 8_000], tone(hertz, 0.5)].concat());
            assert_eq!((steps, all.len()), (150, 150 * PITCHES));
            let raw = |pitch: usize| all[pitch * steps + 100];
            assert!((0..PITCHES).all(|pitch| raw(pitch).is_finite()));
            filters()
                .iter()
                .enumerate()
                .max_by(|a, b| {
                    let energy = |(first, weights): &(usize, Vec<f32>)| {
                        let bin = (hertz * SIZE as f32 / RATE).round() as usize;
                        bin.checked_sub(*first).and_then(|i| weights.get(i)).copied().unwrap_or(0.0)
                    };
                    energy(a.1).total_cmp(&energy(b.1))
                })
                .map(|(pitch, _)| pitch)
        };
        assert!(loudest(300.0) < loudest(1_000.0) && loudest(1_000.0) < loudest(4_000.0));
    }

    #[test]
    fn how_loud_it_is_does_not_matter() {
        let mel = Mel::default();
        let speech: Vec<f32> = tone(440.0, 0.4).iter().enumerate().map(|(i, s)| s * (i as f32 / 900.0).sin()).collect();
        let quiet: Vec<f32> = speech.iter().map(|sample| sample / 4.0).collect();
        let (loud, quiet) = (mel.of(&speech).0, mel.of(&quiet).0);
        let apart = loud.iter().zip(&quiet).map(|(a, b)| (a - b).abs()).sum::<f32>() / loud.len() as f32;
        assert!(apart < 0.1, "{apart}");
    }

    #[test]
    fn hardly_any_sound_is_no_trouble() {
        let mel = Mel::default();
        assert_eq!(mel.of(&[]).1, 0);
        assert!(mel.of(&[0.1; 200]).0.iter().chain(&mel.of(&[0.0; 1_000]).0).all(|value| value.is_finite()));
    }
}
