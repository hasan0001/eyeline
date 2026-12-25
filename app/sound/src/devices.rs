use crate::mouth;
use crate::room::{Event, Trouble};
use crate::slicer::Resampler;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Data, ErrorKind, FromSample, Sample, SampleFormat, SizedSample, Stream, SupportedStreamConfig};
use std::collections::VecDeque;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};

/// What is still to be heard, `mouth::RATE` samples a second.
pub type Waiting = Arc<Mutex<VecDeque<f32>>>;

/// A microphone and loudspeakers. What happens in them comes as events that have the number with which they were opened.
pub trait Devices {
    /// Gives how many samples a second it has.
    fn open_microphone(&mut self, number: u64) -> Result<u32, Trouble>;
    fn close_microphone(&mut self);
    /// They play what is in `waiting`, and silence when there is nothing.
    fn open_loudspeakers(&mut self, number: u64, waiting: Waiting) -> Result<u32, Trouble>;
    fn close_loudspeakers(&mut self);
}

/// Those that the person has chosen in the settings of the system.
pub struct Chosen {
    events: Sender<Event>,
    microphone: Option<Stream>,
    loudspeakers: Option<Stream>,
}

impl Chosen {
    pub fn new(events: Sender<Event>) -> Self {
        Self { events, microphone: None, loudspeakers: None }
    }

    /// Tells that a device is gone or has changed. Other troubles pass by themselves.
    fn watch(&self, number: u64) -> impl FnMut(cpal::Error) + Send + 'static {
        let events = self.events.clone();
        move |fault| {
            if !matches!(fault.kind(), ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceBusy) {
                drop(events.send(Event::Lost(number)));
            }
        }
    }
}

impl Devices for Chosen {
    fn open_microphone(&mut self, number: u64) -> Result<u32, Trouble> {
        self.microphone = None;
        let device = cpal::default_host().default_input_device().ok_or(Trouble::Missing)?;
        let config = device.default_input_config()?;
        let (format, rate, channels) = form(&config);
        let events = self.events.clone();
        let hear = move |data: &Data, _: &cpal::InputCallbackInfo| {
            let samples = numbers(data, format);
            drop(events.send(Event::Captured(number, as_one(&samples, channels))));
        };
        let stream = device.build_input_stream_raw(config.into(), format, hear, self.watch(number), None)?;
        stream.play()?;
        self.microphone = Some(stream);
        Ok(rate)
    }

    fn close_microphone(&mut self) {
        self.microphone = None;
    }

    fn open_loudspeakers(&mut self, number: u64, waiting: Waiting) -> Result<u32, Trouble> {
        self.loudspeakers = None;
        let device = cpal::default_host().default_output_device().ok_or(Trouble::Missing)?;
        let config = device.default_output_config()?;
        let (format, rate, channels) = form(&config);
        let events = self.events.clone();
        let mut source = Source::new(waiting, rate);
        let play = move |data: &mut Data, _: &cpal::OutputCallbackInfo| {
            let samples = source.next(data.len() / channels);
            fill(data, format, &samples, channels);
            drop(events.send(Event::Played(number, samples)));
        };
        let stream = device.build_output_stream_raw(config.into(), format, play, self.watch(number), None)?;
        stream.play()?;
        self.loudspeakers = Some(stream);
        Ok(rate)
    }

    fn close_loudspeakers(&mut self) {
        self.loudspeakers = None;
    }
}

fn form(config: &SupportedStreamConfig) -> (SampleFormat, u32, usize) {
    (config.sample_format(), config.sample_rate(), usize::from(config.channels()).max(1))
}

/// Takes what waits to be heard, with as many samples a second as the loudspeakers want.
pub struct Source {
    waiting: Waiting,
    resampler: Resampler,
    ready: VecDeque<f32>,
}

impl Source {
    pub fn new(waiting: Waiting, rate: u32) -> Self {
        Self { waiting, resampler: Resampler::new(mouth::RATE, rate), ready: VecDeque::new() }
    }

    /// With silence, when nothing waits.
    pub fn next(&mut self, count: usize) -> Vec<f32> {
        while self.ready.len() < count {
            let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
            let enough = waiting.len().min(BIT);
            let mut bit: Vec<f32> = waiting.drain(..enough).collect();
            drop(waiting);
            bit.resize(BIT, 0.0);
            self.ready.extend(self.resampler.feed(&bit));
        }
        self.ready.drain(..count).collect()
    }
}

/// So many samples are taken at once: 2 ms.
const BIT: usize = 48;

/// One channel out of many. Some microphones have channels with nothing in them.
fn as_one(samples: &[f32], channels: usize) -> Vec<f32> {
    let used = (0..channels).filter(|channel| samples.iter().skip(*channel).step_by(channels).any(|s| *s != 0.0));
    let used = used.count().max(1) as f32;
    samples.chunks_exact(channels).map(|frame| frame.iter().sum::<f32>() / used).collect()
}

/// Whatever kind of numbers the device uses.
fn numbers(data: &Data, format: SampleFormat) -> Vec<f32> {
    fn all<T: SizedSample>(data: &Data) -> Vec<f32>
    where
        f32: FromSample<T>,
    {
        data.as_slice::<T>().unwrap_or(&[]).iter().map(|sample| f32::from_sample(*sample)).collect()
    }
    match format {
        SampleFormat::F32 => all::<f32>(data),
        SampleFormat::F64 => all::<f64>(data),
        SampleFormat::I8 => all::<i8>(data),
        SampleFormat::I16 => all::<i16>(data),
        SampleFormat::I24 => all::<cpal::I24>(data),
        SampleFormat::I32 => all::<i32>(data),
        SampleFormat::U8 => all::<u8>(data),
        SampleFormat::U16 => all::<u16>(data),
        SampleFormat::U32 => all::<u32>(data),
        _ => Vec::new(),
    }
}

/// The same sound for both ears. More channels than two stay silent.
fn fill(data: &mut Data, format: SampleFormat, samples: &[f32], channels: usize) {
    fn all<T: SizedSample + FromSample<f32>>(data: &mut Data, samples: &[f32], channels: usize) {
        let Some(out) = data.as_slice_mut::<T>() else { return };
        for (frame, sample) in out.chunks_exact_mut(channels).zip(samples) {
            for (i, to) in frame.iter_mut().enumerate() {
                *to = if i < 2 { T::from_sample(sample.clamp(-1.0, 1.0)) } else { T::EQUILIBRIUM };
            }
        }
    }
    match format {
        SampleFormat::F32 => all::<f32>(data, samples, channels),
        SampleFormat::F64 => all::<f64>(data, samples, channels),
        SampleFormat::I8 => all::<i8>(data, samples, channels),
        SampleFormat::I16 => all::<i16>(data, samples, channels),
        SampleFormat::I24 => all::<cpal::I24>(data, samples, channels),
        SampleFormat::I32 => all::<i32>(data, samples, channels),
        SampleFormat::U8 => all::<u8>(data, samples, channels),
        SampleFormat::U16 => all::<u16>(data, samples, channels),
        SampleFormat::U32 => all::<u32>(data, samples, channels),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unused_channels_make_nothing_quieter() {
        assert_eq!(as_one(&[0.5, 0.0, 0.25, 0.0], 2), [0.5, 0.25]);
        assert_eq!(as_one(&[0.5, 0.3, 0.1, 0.3], 2), [0.4, 0.2]);
        assert_eq!(as_one(&[0.0, 0.0], 2), [0.0]);
    }

    #[test]
    fn what_waits_is_played_whole_and_then_silence() {
        let waiting = Waiting::default();
        waiting.lock().unwrap().extend(vec![0.5; 2_400]);
        let mut source = Source::new(Arc::clone(&waiting), 48_000);
        let sound: Vec<f32> = (0..20).flat_map(|_| source.next(441)).collect();
        assert_eq!(sound.len(), 20 * 441);
        assert!((sound.iter().sum::<f32>() - 0.5 * 4_800.0).abs() < 5.0, "{}", sound.iter().sum::<f32>());
        assert!(sound[5_000..].iter().all(|sample| sample.abs() < 1e-6) && waiting.lock().unwrap().is_empty());
    }
}
