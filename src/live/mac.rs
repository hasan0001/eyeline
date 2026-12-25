//! ScreenCaptureKit into VideoToolbox. The captured surface goes straight to the hardware
//! encoder; this process never reads a raw pixel.

use super::{Config, Live, Unit, annex_b, is_key, video_size};
use crate::hub::lock;
use crate::sck::{Shape, Shared, Stream};
use block2::RcBlock;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_media::{
    CMSampleBuffer, CMTime, CMVideoFormatDescriptionGetH264ParameterSetAtIndex, kCMTimeInvalid, kCMVideoCodecType_H264,
};
use objc2_core_video::{CVImageBuffer, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange};
use objc2_video_toolbox::{
    VTCompressionSession, VTSessionSetProperty, kVTCompressionPropertyKey_AllowFrameReordering,
    kVTCompressionPropertyKey_AverageBitRate, kVTCompressionPropertyKey_ExpectedFrameRate,
    kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration, kVTCompressionPropertyKey_ProfileLevel,
    kVTCompressionPropertyKey_RealTime, kVTEncodeFrameOptionKey_ForceKeyFrame, kVTProfileLevel_H264_High_AutoLevel,
    kVTVideoEncoderSpecification_EnableLowLatencyRateControl,
};
use std::ptr::{NonNull, null_mut};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const KEY_EVERY_SECONDS: i32 = 10;

struct Encoder {
    session: CFRetained<VTCompressionSession>,
    force_key: CFRetained<CFDictionary<CFString, CFType>>,
    /// The newest picture, kept to send again while the screen stands still.
    last: Option<CFRetained<CVImageBuffer>>,
    started: Instant,
    last_micros: u64,
    size: (u32, u32),
}

impl Encoder {
    fn new(size: (u32, u32), cfg: Config) -> Result<Encoder, String> {
        let yes: &CFType = CFBoolean::new(true).as_ref();
        let low_latency: CFRetained<CFDictionary<CFString, CFType>> =
            CFDictionary::from_slices(&[unsafe { kVTVideoEncoderSpecification_EnableLowLatencyRateControl }], &[yes]);
        let mut out: *mut VTCompressionSession = null_mut();
        let status = unsafe {
            VTCompressionSession::create(
                None,
                size.0 as i32,
                size.1 as i32,
                kCMVideoCodecType_H264,
                Some(low_latency.as_opaque()),
                None,
                None,
                None,
                null_mut(),
                NonNull::from(&mut out),
            )
        };
        let session = NonNull::new(out)
            .filter(|_| status == 0)
            .map(|p| unsafe { CFRetained::from_raw(p) })
            .ok_or_else(|| format!("the video encoder did not start (VideoToolbox {status})"))?;
        let set = |key: &CFString, value: &CFType| {
            let status = unsafe { VTSessionSetProperty(session.as_ref(), key, Some(value)) };
            (status == 0)
                .then_some(())
                .ok_or_else(|| format!("the video encoder refused {key} (VideoToolbox {status})"))
        };
        unsafe {
            set(kVTCompressionPropertyKey_RealTime, yes)?;
            set(kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_H264_High_AutoLevel.as_ref())?;
            set(kVTCompressionPropertyKey_AllowFrameReordering, CFBoolean::new(false).as_ref())?;
            set(kVTCompressionPropertyKey_AverageBitRate, CFNumber::new_i32(cfg.bits_per_second as i32).as_ref())?;
            set(kVTCompressionPropertyKey_ExpectedFrameRate, CFNumber::new_i32(cfg.fps as i32).as_ref())?;
            set(kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration, CFNumber::new_i32(KEY_EVERY_SECONDS).as_ref())?;
        }
        let force_key = CFDictionary::from_slices(&[unsafe { kVTEncodeFrameOptionKey_ForceKeyFrame }], &[yes]);
        Ok(Encoder { session, force_key, last: None, started: Instant::now(), last_micros: 0, size })
    }

    fn encode(&mut self, image: CFRetained<CVImageBuffer>, live: &Arc<Live>) -> Result<(), String> {
        self.last_micros = (self.started.elapsed().as_micros() as u64).max(self.last_micros + 1);
        let (micros, (width, height), sink) = (self.last_micros, self.size, live.clone());
        let done = RcBlock::new(move |status: i32, _flags, sample: *mut CMSampleBuffer| {
            let sample = unsafe { sample.as_ref() }.filter(|_| status == 0);
            if let Some((data, key)) = sample.and_then(compressed) {
                sink.publish(Unit { data: data.into(), key, micros, width, height });
            }
        });
        let key = live.want_key.swap(false, SeqCst);
        let status = unsafe {
            self.session.encode_frame_with_output_handler(
                &image,
                CMTime::new(micros as i64, 1_000_000),
                kCMTimeInvalid,
                key.then(|| self.force_key.as_opaque()),
                null_mut(),
                RcBlock::as_ptr(&done),
            )
        };
        self.last = Some(image);
        (status == 0).then_some(()).ok_or_else(|| format!("the video encoder stopped (VideoToolbox {status})"))
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe {
            self.session.complete_frames(kCMTimeInvalid);
            self.session.invalidate();
        }
    }
}

/// The Annex B bytes of an encoded sample, and whether decoding can start there.
fn compressed(sample: &CMSampleBuffer) -> Option<(Vec<u8>, bool)> {
    unsafe {
        let block = sample.data_buffer()?;
        let mut avcc = vec![0u8; block.data_length()];
        if block.copy_data_bytes(0, avcc.len(), NonNull::new(avcc.as_mut_ptr().cast())?) != 0 {
            return None;
        }
        let key = is_key(&avcc);
        let mut sets: Vec<&[u8]> = Vec::new();
        let format = sample.format_description()?;
        if key {
            for index in 0..2 {
                let (mut at, mut len) = (std::ptr::null(), 0usize);
                let status = CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                    &format,
                    index,
                    &mut at,
                    &mut len,
                    null_mut(),
                    null_mut(),
                );
                if status != 0 || at.is_null() {
                    return None;
                }
                sets.push(std::slice::from_raw_parts(at, len));
            }
        }
        annex_b(&sets, &avcc).map(|data| (data, key))
    }
}

pub struct Source {
    stream: Stream,
    encoder: Arc<Mutex<Shared<Encoder>>>,
    live: Arc<Live>,
}

impl Source {
    pub fn start(cfg: Config, live: Arc<Live>) -> Result<Source, String> {
        let (monitor, screen) = crate::capture::display(cfg.monitor)?;
        let size = video_size((screen.width, screen.height), cfg.max_edge);
        let encoder = Arc::new(Mutex::new(Shared(Encoder::new(size, cfg)?)));
        let shape = Shape { size, pixels: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, fps: cfg.fps, queue: 4 };
        let (into, sink) = (encoder.clone(), live.clone());
        let id = monitor.id().map_err(|e| e.to_string())?;
        let take = move |image| lock(&into).0.encode(image, &sink);
        Ok(Source { stream: Stream::open(id, crate::bar::BUNDLE_ID, shape, take)?, encoder, live })
    }

    /// See `Stream::end`.
    pub fn end(&self) -> Option<Result<(), String>> {
        self.stream.end()
    }

    /// Encode the newest picture once more.
    pub fn repeat(&self) -> Result<(), String> {
        let mut encoder = lock(&self.encoder);
        let Some(image) = encoder.0.last.clone() else { return Ok(()) };
        encoder.0.encode(image, &self.live)
    }
}
