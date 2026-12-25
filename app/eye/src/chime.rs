//! Two short soft sounds, for somebody who has their eyes closed. They go through the same loudspeakers as the voice, and it is no
//! problem when there are none.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Data, FromSample, SampleFormat, SizedSample};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chime {
    /// They may open their eyes again: a small bell.
    Open,
    /// Their eyes have been closed for long enough. It clicks when they open them.
    Tap,
}

impl Chime {
    /// Each of its tones: how high, when it begins, how fast it goes (all in seconds), and how loud.
    fn tones(self) -> &'static [(f32, f32, f32, f32)] {
        match self {
            Chime::Open => &[(880.0, 0.0, 0.16, 0.12), (1318.5, 0.09, 0.2, 0.12), (2637.0, 0.09, 0.08, 0.02)],
            Chime::Tap => &[(1760.0, 0.0, 0.025, 0.1), (3520.0, 0.0, 0.01, 0.03)],
        }
    }

    fn lasts(self) -> f32 {
        match self {
            Chime::Open => 1.0,
            Chime::Tap => 0.16,
        }
    }

    fn samples(self, rate: u32) -> Vec<f32> {
        // From nothing to its full strength, so that it does not crack.
        const RISES: f32 = 0.004;
        let at = |sample: u32| {
            let time = sample as f32 / rate as f32;
            let end = ((self.lasts() - time) / 0.02).clamp(0.0, 1.0);
            let tone = |&(high, begins, goes, loud): &(f32, f32, f32, f32)| {
                let gone = time - begins;
                let is_there = gone >= 0.0;
                let strength = loud * (gone / RISES).min(1.0) * (-gone / goes).exp();
                if is_there { strength * (std::f32::consts::TAU * high * gone).sin() } else { 0.0 }
            };
            self.tones().iter().map(tone).sum::<f32>() * end
        };
        (0..(self.lasts() * rate as f32) as u32).map(at).collect()
    }

    /// Plays it on a thread of its own.
    pub fn play(self) {
        let _ = std::thread::Builder::new().name("chime".into()).spawn(move || {
            if let Err(problem) = self.sound() {
                eprintln!("A sound could not be played: {problem}");
            }
        });
    }

    fn sound(self) -> Result<(), Box<dyn std::error::Error>> {
        let device = cpal::default_host().default_output_device().ok_or("there are no loudspeakers")?;
        let config = device.default_output_config()?;
        let (format, channels) = (config.sample_format(), usize::from(config.channels()).max(1));
        let mut samples = self.samples(config.sample_rate()).into_iter();
        let play = move |data: &mut Data, _: &cpal::OutputCallbackInfo| {
            let some: Vec<f32> = samples.by_ref().take(data.len() / channels).collect();
            match format {
                SampleFormat::F32 => fill::<f32>(data, &some, channels),
                SampleFormat::I16 => fill::<i16>(data, &some, channels),
                SampleFormat::U16 => fill::<u16>(data, &some, channels),
                SampleFormat::I32 => fill::<i32>(data, &some, channels),
                _ => {}
            }
        };
        let stream = device.build_output_stream_raw(config.into(), format, play, |_| {}, None)?;
        stream.play()?;
        // The last of it is still on its way when all has been given.
        std::thread::sleep(Duration::from_secs_f32(self.lasts() + 0.25));
        Ok(())
    }
}

/// The same on each channel, and silence after the end.
fn fill<T: SizedSample + FromSample<f32>>(data: &mut Data, samples: &[f32], channels: usize) {
    let Some(places) = data.as_slice_mut::<T>() else { return };
    let mut samples = samples.iter();
    for frame in places.chunks_mut(channels) {
        frame.fill(T::from_sample(samples.next().copied().unwrap_or(0.0)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_soft_and_does_not_crack() {
        for chime in [Chime::Open, Chime::Tap] {
            let samples = chime.samples(48000);
            let loudest = samples.iter().fold(0.0f32, |most, sample| most.max(sample.abs()));
            assert!(loudest > 0.05 && loudest < 0.3, "{chime:?} {loudest}");
            assert!(samples[0].abs() < 0.001 && samples[samples.len() - 1].abs() < 0.001, "{chime:?}");
        }
    }
}
