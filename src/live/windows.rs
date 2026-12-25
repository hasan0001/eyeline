//! Desktop duplication into Media Foundation. The graphics card shrinks and compresses the picture, so that this process
//! never reads a raw pixel. Where the card has no encoder, the processor does the same.

use super::{Config, Live, Unit, nv12, startable, video_size};
use crate::duplication::{No, Picture, Stream, Turn};
use crate::encode::resize_rgba;
use crate::hub::lock;
use fast_image_resize::Resizer;
use std::ffi::c_void;
use std::mem::{ManuallyDrop, transmute};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{E_NOTIMPL, FARPROC, HMODULE};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BOOL, Error, GUID, HRESULT, Interface, PCSTR, Result as Asked, s, w};

const KEY_EVERY_SECONDS: u32 = 10;
/// An encoder that has given nothing after this long never will.
const SILENT: Duration = Duration::from_secs(4);

/// The graphics card's own encoder did not work, so it is not tried again.
static NO_CARD: AtomicBool = AtomicBool::new(false);

pub struct Source {
    stream: Stream,
}

impl Source {
    pub fn start(cfg: Config, live: Arc<Live>) -> Result<Source, String> {
        let (monitor, _) = crate::capture::display(cfg.monitor)?;
        let mut video = None;
        let take = move |picture: &Picture| {
            let video = match &mut video {
                Some(video) => video,
                none => none.insert(Video::new(picture, cfg, &live)?),
            };
            video.encode(picture, &live)
        };
        match Stream::open(monitor.id().map_err(|e| e.to_string())?, cfg.fps, take) {
            Ok(stream) => Ok(Source { stream }),
            Err(No::Now(why) | No::Ever(why)) => Err(why),
        }
    }

    pub fn end(&self) -> Option<Result<(), String>> {
        self.stream.end()
    }

    /// Encode the newest picture once more.
    pub fn repeat(&self) -> Result<(), String> {
        self.stream.again();
        Ok(())
    }
}

/// What turns pictures into video.
struct Video {
    way: Way,
    /// The picture before it was turned, and the video.
    from: ((u32, u32), Turn),
    size: (u32, u32),
    cfg: Config,
    started: Instant,
    last_micros: u64,
}

enum Way {
    Card(Painter, Arc<Line>),
    Processor(Box<Slow>),
}

fn failed(e: Error) -> String {
    format!("the video encoder stopped ({})", e.message())
}

impl Video {
    fn new(picture: &Picture, cfg: Config, live: &Arc<Live>) -> Result<Video, String> {
        let size = video_size(picture.turn.size(picture.size), cfg.max_edge);
        let media = MEDIA.as_ref().map_err(Clone::clone)?;
        let card = || -> Asked<Way> {
            if NO_CARD.load(SeqCst) {
                return Err(Error::from_hresult(E_NOTIMPL));
            }
            let painter = Painter::new(picture, size)?;
            Ok(Way::Card(painter, Line::start(media, picture.device, size, cfg, live)?))
        };
        let way = card().or_else(|e| {
            crate::trace(|| format!("the processor makes the video, because the graphics card does not ({e})"));
            Slow::new(media, size, cfg).map(|slow| Way::Processor(Box::new(slow)))
        });
        let way = way.map_err(|e| format!("this Windows has no video encoder ({})", e.message()))?;
        let from = (picture.size, picture.turn);
        Ok(Video { way, from, size, cfg, started: Instant::now(), last_micros: 0 })
    }

    fn encode(&mut self, picture: &Picture, live: &Arc<Live>) -> Result<(), String> {
        if (picture.size, picture.turn) != self.from {
            *self = Video::new(picture, self.cfg, live)?;
        }
        self.last_micros = (self.started.elapsed().as_micros() as u64).max(self.last_micros + 1);
        let key = live.want_key.swap(false, SeqCst);
        match &mut self.way {
            Way::Card(painter, line) => {
                let sample = painter.paint(picture).and_then(|t| line.sample(&t, self.size)).map_err(failed)?;
                line.put(sample, self.last_micros, key)
            }
            Way::Processor(slow) => slow.encode(picture, self.last_micros, key, live),
        }
    }
}

/// The part of Media Foundation that is used here. It is looked for only now, because some editions of Windows come
/// without it, and there eyeline has to start all the same.
struct Media {
    media_type: Make,
    sample: Make,
    memory: MakeMemory,
    surface: MakeSurface,
    manager: MakeManager,
    encoders: ListEncoders,
}

type Make = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type MakeMemory = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
type MakeSurface = unsafe extern "system" fn(*const GUID, *mut c_void, u32, BOOL, *mut *mut c_void) -> HRESULT;
type MakeManager = unsafe extern "system" fn(*mut u32, *mut *mut c_void) -> HRESULT;
type Kind = *const MFT_REGISTER_TYPE_INFO;
type ListEncoders =
    unsafe extern "system" fn(GUID, u32, Kind, Kind, *mut *mut Option<IMFActivate>, *mut u32) -> HRESULT;
type Start = unsafe extern "system" fn(u32, u32) -> HRESULT;

static MEDIA: LazyLock<Result<Media, String>> = LazyLock::new(|| {
    let missing = |_: Error| "this Windows has no Media Foundation, which the live video needs".to_string();
    crate::apps::use_objects();
    let load = || unsafe {
        let library = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        // SAFETY: these are the types under which Windows documents each of them.
        let start = transmute::<FARPROC, Start>(find(library, s!("MFStartup"))?);
        let media = Media {
            media_type: transmute::<FARPROC, Make>(find(library, s!("MFCreateMediaType"))?),
            sample: transmute::<FARPROC, Make>(find(library, s!("MFCreateSample"))?),
            memory: transmute::<FARPROC, MakeMemory>(find(library, s!("MFCreateMemoryBuffer"))?),
            surface: transmute::<FARPROC, MakeSurface>(find(library, s!("MFCreateDXGISurfaceBuffer"))?),
            manager: transmute::<FARPROC, MakeManager>(find(library, s!("MFCreateDXGIDeviceManager"))?),
            encoders: transmute::<FARPROC, ListEncoders>(find(library, s!("MFTEnumEx"))?),
        };
        start(MF_VERSION, MFSTARTUP_LITE).ok()?;
        Ok(media)
    };
    load().map_err(missing)
});

/// A function of a library, which is there.
fn find(library: HMODULE, name: PCSTR) -> Asked<FARPROC> {
    let found = unsafe { GetProcAddress(library, name) };
    if found.is_none() { Err(Error::from_thread()) } else { Ok(found) }
}

/// What a function that hands out an object has made.
fn made<T: Interface>(make: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Asked<T> {
    let mut at = null_mut();
    make(&mut at).ok()?;
    // SAFETY: it succeeded, so this is the object, and it is ours.
    if at.is_null() { Err(Error::empty()) } else { Ok(unsafe { T::from_raw(at) }) }
}

/// An encoder that has been told what it gets and what it has to give.
struct Codec {
    media: &'static Media,
    encoder: IMFTransform,
    options: Option<ICodecAPI>,
    /// How large a place it needs for what it gives, if it does not bring one.
    room: Option<u32>,
    each: i64,
}

// SAFETY: Media Foundation's objects may be used from every thread, one at a time.
unsafe impl Send for Codec {}

impl Codec {
    fn new(media: &'static Media, encoder: IMFTransform, size: (u32, u32), cfg: Config) -> Asked<Codec> {
        let options = encoder.cast::<ICodecAPI>().ok();
        let codec = Codec { media, encoder, options, room: None, each: 10_000_000 / i64::from(cfg.fps.max(1)) };
        let type_of = |format: &GUID| -> Asked<IMFMediaType> {
            let about: IMFMediaType = made(|at| unsafe { (media.media_type)(at) })?;
            let two = |a: u32, b: u32| u64::from(a) << 32 | u64::from(b);
            unsafe {
                about.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                about.SetGUID(&MF_MT_SUBTYPE, format)?;
                about.SetUINT64(&MF_MT_FRAME_SIZE, two(size.0, size.1))?;
                about.SetUINT64(&MF_MT_FRAME_RATE, two(cfg.fps, 1))?;
                about.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, two(1, 1))?;
                about.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                about.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
                about.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
                about.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
                about.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
            }
            Ok(about)
        };
        // Some encoders take these only before they know the format, and others only after it.
        codec.prefer(cfg);
        unsafe {
            let out = type_of(&MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, cfg.bits_per_second)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            codec.encoder.SetOutputType(0, &out, 0)?;
            codec.encoder.SetInputType(0, &type_of(&MFVideoFormat_NV12)?, 0)?;
        }
        codec.prefer(cfg);
        let about = unsafe { codec.encoder.GetOutputStreamInfo(0) }?;
        let brings = (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32;
        let room = (about.dwFlags & brings == 0).then_some(about.cbSize.max(size.0 * size.1));
        Ok(Codec { room, ..codec })
    }

    /// No picture waits for a later one, and nobody has to wait for a complete one longer than the Mac lets them. What
    /// an encoder does not know of this it leaves out.
    fn prefer(&self, cfg: Config) {
        self.set(&CODECAPI_AVLowLatencyMode, true.into());
        self.set(&CODECAPI_AVEncCommonRateControlMode, (eAVEncCommonRateControlMode_CBR.0 as u32).into());
        self.set(&CODECAPI_AVEncCommonMeanBitRate, cfg.bits_per_second.into());
        self.set(&CODECAPI_AVEncMPVDefaultBPictureCount, 0u32.into());
        self.set(&CODECAPI_AVEncMPVGOPSize, (cfg.fps * KEY_EVERY_SECONDS).into());
    }

    fn set(&self, what: &GUID, to: VARIANT) {
        if let Some(options) = &self.options {
            let _ = unsafe { options.SetValue(what, &to) };
        }
    }

    fn tell(&self, message: MFT_MESSAGE_TYPE) -> Asked<()> {
        unsafe { self.encoder.ProcessMessage(message, 0) }
    }

    fn put(&self, sample: &IMFSample, micros: u64, key: bool) -> Asked<()> {
        if key {
            self.set(&CODECAPI_AVEncVideoForceKeyFrame, 1u32.into());
        }
        unsafe {
            sample.SetSampleTime(micros as i64 * 10)?;
            sample.SetSampleDuration(self.each)?;
            self.encoder.ProcessInput(0, sample, 0)
        }
    }

    /// The next compressed picture: its bytes, whether decoding can start there, and when it was taken.
    fn get(&self) -> Asked<Option<(Vec<u8>, bool, u64)>> {
        let mut into = None;
        if let Some(room) = self.room {
            let sample: IMFSample = made(|at| unsafe { (self.media.sample)(at) })?;
            let memory: IMFMediaBuffer = made(|at| unsafe { (self.media.memory)(room, at) })?;
            unsafe { sample.AddBuffer(&memory) }?;
            into = Some(sample);
        }
        let mut out = [MFT_OUTPUT_DATA_BUFFER { pSample: ManuallyDrop::new(into), ..Default::default() }];
        let mut status = 0;
        let got = unsafe { self.encoder.ProcessOutput(0, &mut out, &mut status) };
        let [out] = out;
        // Both are ours from here on, also when it failed.
        let (sample, _) = (ManuallyDrop::into_inner(out.pSample), ManuallyDrop::into_inner(out.pEvents));
        match got {
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
            Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                let now = unsafe { self.encoder.GetOutputAvailableType(0, 0) }?;
                unsafe { self.encoder.SetOutputType(0, &now, 0) }?;
                return Ok(None);
            }
            other => other?,
        }
        let Some(sample) = sample else { return Ok(None) };
        let (buffer, time) = unsafe { (sample.ConvertToContiguousBuffer()?, sample.GetSampleTime()?) };
        let (mut at, mut length) = (null_mut(), 0);
        let bytes = unsafe {
            buffer.Lock(&mut at, None, Some(&mut length))?;
            // SAFETY: until it is unlocked, this many bytes lie there.
            let bytes = std::slice::from_raw_parts(at, length as usize).to_vec();
            buffer.Unlock()?;
            bytes
        };
        let (bytes, key) = startable(bytes, || self.header().unwrap_or_default());
        Ok(Some((bytes, key, time.max(0) as u64 / 10)))
    }

    /// The parameter sets, which some encoders tell only here.
    fn header(&self) -> Asked<Vec<u8>> {
        unsafe {
            let about = self.encoder.GetOutputCurrentType(0)?;
            let mut header = vec![0u8; about.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER)? as usize];
            about.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut header, None)?;
            Ok(header)
        }
    }
}

fn publish(live: &Live, (bytes, key, micros): (Vec<u8>, bool, u64), (width, height): (u32, u32)) {
    if !bytes.is_empty() {
        live.publish(Unit { data: bytes.into(), key, micros, width, height });
    }
}

/// The encoder of the graphics card. It says by itself when it wants a picture and when it has one.
struct Line {
    state: Mutex<State>,
    /// It ends the encoder.
    switch: IMFActivate,
}

struct State {
    codec: Codec,
    /// How many pictures it wants now.
    wants: u32,
    /// The newest one that it has not been given yet.
    waiting: Option<(IMFSample, u64, bool)>,
    /// When it was first given one, until it has given one back.
    silent: Option<Instant>,
    spoke: bool,
    end: Option<String>,
}

// SAFETY: as for `Codec`; the lock lets one thread at a time use them, and the switch is only used at the end.
unsafe impl Send for Line {}
unsafe impl Sync for Line {}

impl State {
    fn feed(&mut self) -> Asked<()> {
        if self.wants > 0
            && let Some((sample, micros, key)) = self.waiting.take()
        {
            self.wants -= 1;
            self.codec.put(&sample, micros, key)?;
            if !self.spoke {
                self.silent.get_or_insert_with(Instant::now);
            }
        }
        Ok(())
    }
}

impl Line {
    fn start(
        media: &'static Media,
        device: &ID3D11Device,
        size: (u32, u32),
        cfg: Config,
        live: &Arc<Live>,
    ) -> Asked<Arc<Line>> {
        let mut token = 0;
        let manager: IMFDXGIDeviceManager = made(|at| unsafe { (media.manager)(&mut token, at) })?;
        unsafe { manager.ResetDevice(device, token) }?;
        let mut last = Error::from_hresult(E_NOTIMPL);
        for switch in encoders(media)? {
            match Line::with(media, &switch, &manager, size, cfg) {
                Ok(codec) => return Line::run(codec, switch, size, live),
                Err(e) => {
                    let _ = unsafe { switch.ShutdownObject() };
                    last = e;
                }
            }
        }
        Err(last)
    }

    fn with(
        media: &'static Media,
        switch: &IMFActivate,
        manager: &IMFDXGIDeviceManager,
        size: (u32, u32),
        cfg: Config,
    ) -> Asked<Codec> {
        unsafe {
            let encoder: IMFTransform = switch.ActivateObject()?;
            let about = encoder.GetAttributes()?;
            about.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            // One that wants its pictures in the memory of the processor is no better than the slow way.
            if about.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0) == 0 {
                return Err(Error::from_hresult(E_NOTIMPL));
            }
            encoder.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
            let codec = Codec::new(media, encoder, size, cfg)?;
            codec.tell(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING)?;
            codec.tell(MFT_MESSAGE_NOTIFY_START_OF_STREAM)?;
            Ok(codec)
        }
    }

    fn run(codec: Codec, switch: IMFActivate, size: (u32, u32), live: &Arc<Live>) -> Asked<Arc<Line>> {
        struct Events(IMFMediaEventGenerator);
        // SAFETY: as for `Codec`.
        unsafe impl Send for Events {}
        let events = Events(codec.encoder.cast()?);
        let state = State { codec, wants: 0, waiting: None, silent: None, spoke: false, end: None };
        let line = Arc::new(Line { state: Mutex::new(state), switch });
        let (weak, live) = (Arc::downgrade(&line), live.clone());
        let listen = move || {
            let events = events;
            // It fails once the encoder was ended.
            while let Ok(event) = unsafe { events.0.GetEvent(MF_EVENT_FLAG_NONE) } {
                let Some(line) = weak.upgrade() else { return };
                let mut state = lock(&line.state);
                let kind = unsafe { event.GetType() }.unwrap_or_default() as i32;
                let done = if kind == METransformNeedInput.0 {
                    state.wants += 1;
                    state.feed().map(|()| None)
                } else if kind == METransformHaveOutput.0 {
                    (state.spoke, state.silent) = (true, None);
                    state.codec.get()
                } else {
                    Ok(None)
                };
                match done {
                    Ok(unit) => {
                        drop(state);
                        unit.into_iter().for_each(|unit| publish(&live, unit, size));
                    }
                    Err(e) => {
                        state.end = Some(failed(e));
                        return;
                    }
                }
            }
        };
        std::thread::Builder::new().name("video".into()).spawn(listen).map_err(|_| Error::from_thread())?;
        Ok(line)
    }

    /// A picture on the graphics card as Media Foundation takes it.
    fn sample(&self, picture: &ID3D11Texture2D, (w, h): (u32, u32)) -> Asked<IMFSample> {
        let media = lock(&self.state).codec.media;
        let buffer: IMFMediaBuffer =
            made(|at| unsafe { (media.surface)(&ID3D11Texture2D::IID, picture.as_raw(), 0, false.into(), at) })?;
        let sample: IMFSample = made(|at| unsafe { (media.sample)(at) })?;
        unsafe {
            buffer.SetCurrentLength(w * h * 3 / 2)?;
            sample.AddBuffer(&buffer)?;
        }
        Ok(sample)
    }

    /// Hand over a picture, in the place of one that it had no time for.
    fn put(&self, sample: IMFSample, micros: u64, key: bool) -> Result<(), String> {
        let mut state = lock(&self.state);
        if let Some(why) = &state.end {
            NO_CARD.store(true, SeqCst);
            return Err(why.clone());
        }
        if state.silent.is_some_and(|since| since.elapsed() > SILENT) {
            NO_CARD.store(true, SeqCst);
            return Err("the video encoder of the graphics card gives nothing".into());
        }
        let key = key || state.waiting.as_ref().is_some_and(|(.., key)| *key);
        state.waiting = Some((sample, micros, key));
        state.feed().map_err(failed)
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        let state = lock(&self.state);
        let _ = state.codec.tell(MFT_MESSAGE_COMMAND_FLUSH);
        let _ = state.codec.tell(MFT_MESSAGE_NOTIFY_END_STREAMING);
        let _ = unsafe { self.switch.ShutdownObject() };
    }
}

/// The encoders that graphics cards bring along, the best one first.
fn encoders(media: &Media) -> Asked<Vec<IMFActivate>> {
    let of = |format| MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: format };
    let (from, to) = (of(MFVideoFormat_NV12), of(MFVideoFormat_H264));
    let flags = (MFT_ENUM_FLAG_HARDWARE.0 | MFT_ENUM_FLAG_SORTANDFILTER.0) as u32;
    let (mut list, mut count) = (null_mut::<Option<IMFActivate>>(), 0u32);
    unsafe {
        (media.encoders)(MFT_CATEGORY_VIDEO_ENCODER, flags, &from, &to, &mut list, &mut count).ok()?;
        if list.is_null() {
            return Ok(Vec::new());
        }
        // SAFETY: the list holds this many, and each of them is ours, as the list itself.
        let found = (0..count as usize).filter_map(|i| list.add(i).read()).collect();
        CoTaskMemFree(Some(list.cast_const().cast()));
        Ok(found)
    }
}

/// The part of the graphics card that shrinks a picture, turns it upright and gives it the colours of video.
struct Painter {
    device: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    abilities: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    size: (u32, u32),
}

impl Painter {
    fn new(picture: &Picture, size: (u32, u32)) -> Asked<Painter> {
        let (device, context): (ID3D11VideoDevice, ID3D11VideoContext) =
            (picture.device.cast()?, picture.context.cast()?);
        let rate = DXGI_RATIONAL { Numerator: 60, Denominator: 1 };
        let about = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: picture.size.0,
            InputHeight: picture.size.1,
            OutputFrameRate: rate,
            OutputWidth: size.0,
            OutputHeight: size.1,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        unsafe {
            let abilities = device.CreateVideoProcessorEnumerator(&about)?;
            let mut can = D3D11_VIDEO_PROCESSOR_CAPS::default();
            abilities.GetVideoProcessorCaps(&mut can)?;
            let turns = D3D11_VIDEO_PROCESSOR_FEATURE_CAPS_ROTATION.0 as u32;
            if picture.turn != Turn::None && can.FeatureCaps & turns == 0 {
                return Err(Error::from_hresult(E_NOTIMPL));
            }
            let processor = device.CreateVideoProcessor(&abilities, 0)?;
            // The bits of these two say: every number from 0 to 255 for red, green and blue, and BT.709 from 16 to 235.
            let (screen, video) = (2 << 4, 1 << 2 | 1 << 4);
            let space = |bits| D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: bits };
            context.VideoProcessorSetStreamColorSpace(&processor, 0, &space(screen));
            context.VideoProcessorSetOutputColorSpace(&processor, &space(video));
            context.VideoProcessorSetStreamFrameFormat(&processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            // No driver shall make the picture nicer than it is.
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            let turn = match picture.turn {
                Turn::None => D3D11_VIDEO_PROCESSOR_ROTATION_IDENTITY,
                Turn::Quarter => D3D11_VIDEO_PROCESSOR_ROTATION_90,
                Turn::Half => D3D11_VIDEO_PROCESSOR_ROTATION_180,
                Turn::ThreeQuarters => D3D11_VIDEO_PROCESSOR_ROTATION_270,
            };
            context.VideoProcessorSetStreamRotation(&processor, 0, picture.turn != Turn::None, turn);
            Ok(Painter { device, context, abilities, processor, size })
        }
    }

    /// A new picture for the encoder, which may keep it as long as it likes.
    fn paint(&self, picture: &Picture) -> Asked<ID3D11Texture2D> {
        let place = |flags: i32| {
            let about = D3D11_TEXTURE2D_DESC {
                Width: self.size.0,
                Height: self.size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: flags as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut made = None;
            unsafe { picture.device.CreateTexture2D(&about, None, Some(&mut made)) }?;
            made.ok_or_else(Error::empty)
        };
        let drawn_on = D3D11_BIND_RENDER_TARGET.0;
        let video = place(drawn_on | D3D11_BIND_VIDEO_ENCODER.0).or_else(|_| place(drawn_on))?;
        let from = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let to = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let (mut input, mut output) = (None, None);
        unsafe {
            self.device.CreateVideoProcessorInputView(picture.pixels, &self.abilities, &from, Some(&mut input))?;
            self.device.CreateVideoProcessorOutputView(&video, &self.abilities, &to, Some(&mut output))?;
            let output = output.ok_or_else(Error::empty)?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(input),
                ..Default::default()
            };
            let painted = self.context.VideoProcessorBlt(&self.processor, &output, 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            painted.map(|()| video)
        }
    }
}

/// The encoder that Windows brings along, with everything done by the processor.
struct Slow {
    codec: Codec,
    size: (u32, u32),
    kept: Option<ID3D11Texture2D>,
    raw: Vec<u8>,
    small: Vec<u8>,
    colours: Vec<u8>,
    resizer: Resizer,
}

impl Slow {
    fn new(media: &'static Media, size: (u32, u32), cfg: Config) -> Asked<Slow> {
        let encoder: IMFTransform = unsafe { CoCreateInstance(&CLSID_MSH264EncoderMFT, None, CLSCTX_INPROC_SERVER) }?;
        let codec = Codec::new(media, encoder, size, cfg)?;
        codec.tell(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING)?;
        codec.tell(MFT_MESSAGE_NOTIFY_START_OF_STREAM)?;
        let (raw, small, colours) = (Vec::new(), Vec::new(), Vec::new());
        Ok(Slow { codec, size, kept: None, raw, small, colours, resizer: Resizer::new() })
    }

    fn encode(&mut self, picture: &Picture, micros: u64, key: bool, live: &Live) -> Result<(), String> {
        let (w, h) = picture.read(&mut self.kept, &mut self.raw)?;
        let rgba = if (w, h) == self.size {
            &self.raw
        } else {
            resize_rgba(&mut self.resizer, (w, h, &self.raw), self.size, &mut self.small)?;
            &self.small
        };
        nv12::from_rgba(rgba, self.size, &mut self.colours);
        let sample = self.sample().map_err(failed)?;
        self.codec.put(&sample, micros, key).map_err(failed)?;
        while let Some(unit) = self.codec.get().map_err(failed)? {
            publish(live, unit, self.size);
        }
        Ok(())
    }

    fn sample(&self) -> Asked<IMFSample> {
        let media = self.codec.media;
        let length = self.colours.len();
        let sample: IMFSample = made(|at| unsafe { (media.sample)(at) })?;
        let memory: IMFMediaBuffer = made(|at| unsafe { (media.memory)(length as u32, at) })?;
        let mut at = null_mut();
        unsafe {
            memory.Lock(&mut at, None, None)?;
            // SAFETY: the place was made as large as this.
            std::ptr::copy_nonoverlapping(self.colours.as_ptr(), at, length);
            memory.Unlock()?;
            memory.SetCurrentLength(length as u32)?;
            sample.AddBuffer(&memory)?;
        }
        Ok(sample)
    }
}
