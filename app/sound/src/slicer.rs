use std::f64::consts::PI;

/// The ears get so many samples a second.
pub const RATE: u32 = 16_000;
/// So many samples are one piece: 50 ms.
pub const SIZE: usize = 800;

/// 50 ms of sound for the ears.
#[derive(Clone, Debug)]
pub struct Piece {
    pub samples: Vec<f32>,
    /// In decibels: 0 is the loudest there is. It tells whether somebody speaks.
    pub loudness: f32,
    /// How loud whoever speaks arrives at the microphone, see `Loudness`.
    pub near: f32,
    /// The listener counts them.
    pub number: u64,
}

impl Piece {
    pub const SECONDS: f64 = SIZE as f64 / RATE as f64;

    pub fn new(samples: Vec<f32>) -> Self {
        let power = samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len().max(1) as f32;
        let loudness = 10.0 * (power + 1e-10).log10();
        Self { samples, loudness, near: loudness, number: 0 }
    }
}

/// Cuts sound into pieces for the ears.
#[derive(Default)]
pub struct Slicer {
    rest: Vec<f32>,
}

impl Slicer {
    /// 16,000 samples a second.
    pub fn cut(&mut self, samples: &[f32]) -> Vec<Piece> {
        self.rest.extend_from_slice(samples);
        let whole = self.rest.len() / SIZE * SIZE;
        let pieces = self.rest[..whole].chunks(SIZE).map(|piece| Piece::new(piece.to_vec())).collect();
        self.rest.drain(..whole);
        pieces
    }
}

/// Changes how many samples a second a sound has, piece by piece and without a crack between them.
pub struct Resampler {
    /// This many samples come out for `down` that go in.
    up: usize,
    down: usize,
    /// How much each sample around a point in time counts, for every place that the point can have between two samples.
    weights: Vec<Vec<f32>>,
    recent: Vec<f32>,
    /// Where the next sample that comes out lies: this many samples into `recent`, and this many `up`ths.
    at: usize,
    between: usize,
}

/// So many waves of the highest tone count on each side. More let a little more of the highest tones through.
const REACH: f64 = 12.0;

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let (from, to) = (from.max(1) as usize, to.max(1) as usize);
        let common = greatest_common(from, to);
        let (up, down) = (to / common, from / common);
        // What the lower of the two cannot hold is left out, or it would come back as another tone.
        let highest = (to as f64 / from as f64).min(1.0) * 0.94;
        let reach = (REACH / highest).ceil() as usize;
        let weight = |distance: f64| {
            let (x, edge) = (distance * highest * PI, distance / (reach as f64 + 1.0));
            let wave = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
            wave * highest * (0.42 + 0.5 * (PI * edge).cos() + 0.08 * (2.0 * PI * edge).cos())
        };
        let weights = (0..up)
            .map(|between| {
                let place = reach as f64 + between as f64 / up as f64;
                (0..2 * reach + 2).map(|i| weight(i as f64 - place) as f32).collect()
            })
            .collect();
        Self { up, down, weights, recent: vec![0.0; reach], at: 0, between: 0 }
    }

    pub fn feed(&mut self, samples: &[f32]) -> Vec<f32> {
        self.recent.extend_from_slice(samples);
        let mut out = Vec::with_capacity(samples.len() * self.up / self.down + 1);
        let width = self.weights[0].len();
        while self.at + width <= self.recent.len() {
            let around = &self.recent[self.at..self.at + width];
            out.push(around.iter().zip(&self.weights[self.between]).map(|(sample, weight)| sample * weight).sum());
            self.between += self.down;
            self.at += self.between / self.up;
            self.between %= self.up;
        }
        let done = self.at.min(self.recent.len());
        self.recent.drain(..done);
        self.at -= done;
        out
    }
}

fn greatest_common(a: usize, b: usize) -> usize {
    if b == 0 { a } else { greatest_common(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hertz: f64, rate: u32, seconds: f64) -> Vec<f32> {
        let count = (seconds * f64::from(rate)) as usize;
        (0..count).map(|i| (2.0 * PI * hertz * i as f64 / f64::from(rate)).sin() as f32 * 0.5).collect()
    }

    /// As uneven pieces, the way devices give them.
    fn change(samples: &[f32], from: u32, to: u32) -> Vec<f32> {
        let mut resampler = Resampler::new(from, to);
        samples.chunks(441).flat_map(|piece| resampler.feed(piece)).collect()
    }

    fn loudness(samples: &[f32]) -> f32 {
        Piece::new(samples.to_vec()).loudness
    }

    #[test]
    fn a_tone_stays_the_same_at_any_rate() {
        for (from, to) in
            [(48_000, 16_000), (44_100, 16_000), (16_000, 16_000), (8_000, 16_000), (24_000, 44_100), (96_000, 16_000)]
        {
            let out = change(&tone(1_000.0, from, 1.0), from, to);
            assert!(
                (out.len() as f64 - f64::from(to)).abs() < 40.0 * f64::from(to) / f64::from(from).min(16_000.0),
                "{from} {to} {}",
                out.len()
            );
            let expected = tone(1_000.0, to, 1.0);
            let middle = 1_000..out.len().min(expected.len()) - 1_000;
            let apart: Vec<f32> = middle.map(|i| out[i] - expected[i]).collect();
            assert!(loudness(&apart) < -50.0, "{from} to {to}: {} dB", loudness(&apart));
        }
    }

    #[test]
    fn a_tone_that_is_too_high_is_left_out() {
        let out = change(&tone(11_000.0, 48_000, 1.0), 48_000, 16_000);
        assert!(loudness(&out[500..15_000]) < -60.0, "{}", loudness(&out[500..15_000]));
    }

    #[test]
    fn pieces_have_50_ms_and_nothing_is_lost() {
        let mut slicer = Slicer::default();
        let pieces: Vec<Piece> = [500, 500, 1_400, 3].iter().flat_map(|count| slicer.cut(&vec![0.1; *count])).collect();
        assert_eq!(pieces.iter().map(|piece| piece.samples.len()).collect::<Vec<_>>(), [800, 800, 800]);
        assert!((pieces[0].loudness + 20.0).abs() < 0.01);
        assert_eq!(slicer.cut(&vec![0.0; 797]).len(), 1);
    }
}
