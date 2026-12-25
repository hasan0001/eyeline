//! Windows: DirectShow. It is old, but OBS and many others make their cameras only for it, and webcams are in the same list. Here
//! it does no more than bring the bytes: its own filters that turn them into colours are older still, and know not every kind.

mod grabber;

use super::modes::{Mode, RATE, best};
use super::pixels::{Kind, Shape};
use super::running::{Each, Tray, run};
use super::{Camera, Cameras, Open, Trouble};
use grabber::{CLSID_NULL_RENDERER, CLSID_SAMPLE_GRABBER, ISampleGrabber, ISampleGrabberCB, ISampleGrabberCB_Impl};
use std::mem::ManuallyDrop;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use windows::Security::Authorization::AppCapabilityAccess::{AppCapability, AppCapabilityAccessStatus};
use windows::Win32::Foundation::{E_ACCESSDENIED, E_FAIL, S_OK};
use windows::Win32::Media::DirectShow::{
    IAMStreamConfig, IBaseFilter, ICaptureGraphBuilder2, ICreateDevEnum, IGraphBuilder, IMediaControl, IMediaFilter,
    IMediaSample, IPin, PIN_DIRECTION, PINDIR_INPUT, PINDIR_OUTPUT, VIDEO_STREAM_CONFIG_CAPS,
};
use windows::Win32::Media::MediaFoundation::{
    AM_MEDIA_TYPE, CLSID_CaptureGraphBuilder2, CLSID_FilterGraph, CLSID_SystemDeviceEnum,
    CLSID_VideoInputDeviceCategory, FORMAT_VideoInfo, MEDIASUBTYPE_ARGB32, MEDIASUBTYPE_RGB24, MEDIASUBTYPE_RGB32,
    MEDIATYPE_Video, PIN_CATEGORY_CAPTURE, VIDEOINFOHEADER,
};
use windows::Win32::System::Com::StructuredStorage::IPropertyBag;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    IMoniker,
};
use windows::Win32::System::Variant::VARIANT;
use windows_core::{BSTR, GUID, HRESULT, Interface, PCWSTR, Ref, Result, h, implement, w};

/// It keeps nothing: to ask Windows takes a few milliseconds and wakes no camera.
pub struct Filters;

impl Cameras for Filters {
    fn list(&mut self) -> Vec<Camera> {
        let _com = Com::enter();
        monikers().unwrap_or_default().iter().filter_map(|one| about(one).ok()).collect()
    }

    fn open(&mut self, id: &str, each: Each) -> std::result::Result<Box<dyn Open>, Trouble> {
        let id = id.to_owned();
        let drive = move |tray: &Arc<Tray>, runs: &dyn Fn()| {
            let _com = Com::enter();
            let is_it = |one: &IMoniker| about(one).ok().filter(|camera| camera.id == id);
            let all = monikers().unwrap_or_default();
            let (one, camera) = all.iter().find_map(|one| Some((one, is_it(one)?))).ok_or(Trouble::Missing)?;
            if !camera.is_virtual && is_forbidden() {
                return Err(Trouble::Refused);
            }
            // SAFETY: COM is ready in this thread. The code of the camera's maker is loaded here.
            let filter = unsafe { one.BindToObject(None, None) };
            let film = |filter: IBaseFilter| {
                let graph: IGraphBuilder = make(&CLSID_FilterGraph)?;
                // SAFETY: as above.
                unsafe { graph.AddFilter(&filter, w!("Camera"))? };
                film(&graph, &filter, tray, runs)
            };
            filter.and_then(film).map_err(|error| match error.code() {
                E_ACCESSDENIED => Trouble::Refused,
                _ => Trouble::Missing,
            })
        };
        run(drive, each)
    }
}

/// COM, ready in this thread for as long as this is there.
struct Com {
    is_ours: bool,
}

impl Com {
    fn enter() -> Com {
        // SAFETY: when somebody else has made it ready in another way, that is left as it is and serves too.
        Com { is_ours: unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok() }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.is_ours {
            // SAFETY: the other half of `enter`, in the same thread. Everything that was made since has gone.
            unsafe { CoUninitialize() };
        }
    }
}

fn make<T: Interface>(class: &GUID) -> Result<T> {
    // SAFETY: COM is ready in every thread that comes here, and what it gives is counted and let go by itself.
    unsafe { CoCreateInstance(class, None, CLSCTX_INPROC_SERVER) }
}

fn monikers() -> Result<Vec<IMoniker>> {
    let devices: ICreateDevEnum = make(&CLSID_SystemDeviceEnum)?;
    let (mut every, mut all) = (None, Vec::new());
    // SAFETY: as in `make`.
    unsafe {
        devices.CreateClassEnumerator(&CLSID_VideoInputDeviceCategory, &mut every, 0)?;
        // None: there is no camera at all.
        while let Some(every) = &every {
            let mut one = [None];
            let _ = every.Next(&mut one, None);
            let [Some(one)] = one else { break };
            all.push(one);
        }
    }
    Ok(all)
}

fn about(one: &IMoniker) -> Result<Camera> {
    // SAFETY: as in `make`. This reads what is written about it, and does not load the camera itself.
    let bag: IPropertyBag = unsafe { one.BindToStorage(None, None)? };
    let read = |name: PCWSTR| -> Result<String> {
        let mut value = VARIANT::default();
        // SAFETY: as above.
        unsafe { bag.Read(name, &mut value, None)? };
        Ok(BSTR::try_from(&value)?.to_string())
    };
    let path = read(w!("DevicePath")).ok().filter(|path| !path.is_empty());
    let is_virtual = path.as_deref().is_none_or(is_made_up);
    let id = match path {
        Some(path) => path,
        None => {
            // SAFETY: the words are ours to let go.
            unsafe {
                let words = one.GetDisplayName(None, None)?;
                let id = words.to_string();
                CoTaskMemFree(Some(words.0.cast()));
                id?
            }
        }
    };
    let name = read(w!("FriendlyName"))?;
    Ok(Camera { id, name, is_virtual })
}

/// Some programs have a device, but one that is plugged in nowhere.
fn is_made_up(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    [r"\\?\swd#", r"\\?\root#"].iter().any(|start| path.starts_with(start))
}

/// They, or whoever looks after the computer, have switched cameras off in the settings of Windows.
fn is_forbidden() -> bool {
    let access = AppCapability::Create(h!("webcam")).and_then(|camera| camera.CheckAccess());
    matches!(access, Ok(AppCapabilityAccessStatus::DeniedByUser | AppCapabilityAccessStatus::DeniedBySystem))
}

/// A description of pictures, with what belongs to it.
#[derive(Default)]
struct Described(AM_MEDIA_TYPE);

impl Described {
    /// SAFETY: `at` is one that was given to us, or null.
    unsafe fn given(at: *mut AM_MEDIA_TYPE) -> Option<Described> {
        // SAFETY: it moves out of there, and its place is let go.
        unsafe {
            let all = (!at.is_null()).then(|| at.read())?;
            CoTaskMemFree(Some(at.cast()));
            Some(Described(all))
        }
    }

    /// None: it does not say how large they are, or not in the way that every camera knows.
    fn header(&self) -> Option<NonNull<VIDEOINFOHEADER>> {
        let is_known = self.0.majortype == MEDIATYPE_Video && self.0.formattype == FORMAT_VideoInfo;
        let is_whole = self.0.cbFormat as usize >= size_of::<VIDEOINFOHEADER>();
        NonNull::new(self.0.pbFormat.cast()).filter(|_| is_known && is_whole)
    }

    fn shape(&self) -> Option<Shape> {
        // SAFETY: `header` has looked at its kind and its length.
        let bitmap = unsafe { self.header()?.read() }.bmiHeader;
        let kind = kind(&self.0.subtype)?;
        let width = usize::try_from(bitmap.biWidth).ok()?;
        let whole = |bytes: usize| bytes.next_multiple_of(4);
        let stride = match kind {
            Kind::Yuyv | Kind::Uyvy => whole(width * 2),
            Kind::Rgb | Kind::Bgr => whole(width * 3),
            Kind::Rgbx | Kind::Bgrx => width * 4,
            _ => width,
        };
        let is_bitmap = matches!(kind, Kind::Bgr | Kind::Bgrx);
        let is_bottom_up = is_bitmap && bitmap.biHeight > 0;
        Some(Shape { kind, width, height: bitmap.biHeight.unsigned_abs() as usize, stride, is_bottom_up })
    }
}

impl Drop for Described {
    fn drop(&mut self) {
        // SAFETY: both were given to us with it, and are let go once.
        unsafe {
            ManuallyDrop::drop(&mut self.0.pUnk);
            CoTaskMemFree(Some(self.0.pbFormat.cast()));
        }
    }
}

fn kind(subtype: &GUID) -> Option<Kind> {
    // Most have the four letters by which films call them, and the rest of the number is always the same.
    let letters = subtype.data1.to_le_bytes();
    if *subtype == GUID::from_values(subtype.data1, 0, 0x10, [0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71]) {
        return Some(match &letters {
            b"YUY2" | b"YUYV" => Kind::Yuyv,
            b"UYVY" => Kind::Uyvy,
            b"NV12" => Kind::Nv12,
            b"NV21" => Kind::Nv21,
            b"I420" | b"IYUV" => Kind::I420,
            b"YV12" => Kind::Yv12,
            b"MJPG" => Kind::Jpeg,
            _ => return None,
        });
    }
    match *subtype {
        // Windows calls it red, green, blue and means it backwards.
        MEDIASUBTYPE_RGB24 => Some(Kind::Bgr),
        MEDIASUBTYPE_RGB32 | MEDIASUBTYPE_ARGB32 => Some(Kind::Bgrx),
        _ => None,
    }
}

/// So many of these are a second.
const SECOND: f64 = 1e7;

/// Every way in which it can give pictures, each set to the speed nearest to the one that is wanted.
fn offers(pin: &IPin) -> Vec<(Described, Mode)> {
    let mut all = Vec::new();
    let mut add = |one: Option<Described>, fastest: i64, slowest: i64| {
        let Some((one, shape)) = one.and_then(|one| one.shape().map(|shape| (one, shape))) else { return };
        let Some(mut header) = one.header() else { return };
        // SAFETY: as in `shape`, and nobody else has it.
        let time = unsafe { &mut header.as_mut().AvgTimePerFrame };
        if fastest > 0 && slowest >= fastest {
            *time = ((SECOND / RATE) as i64).clamp(fastest, slowest);
        }
        let rate = if *time > 0 { SECOND / *time as f64 } else { RATE };
        all.push((one, Mode { kind: shape.kind, width: shape.width, height: shape.height, rate }));
    };
    // SAFETY: as in `make`, and the memory for the limits is as long as the camera asks for.
    unsafe {
        let (mut count, mut size) = (0, 0);
        let config = pin.cast::<IAMStreamConfig>();
        if let Ok(config) = &config {
            let _ = config.GetNumberOfCapabilities(&mut count, &mut size);
        }
        let mut limits =
            vec![VIDEO_STREAM_CONFIG_CAPS::default(); size as usize / size_of::<VIDEO_STREAM_CONFIG_CAPS>() + 1];
        for at in 0..count {
            let mut one = std::ptr::null_mut();
            if config
                .as_ref()
                .is_ok_and(|config| config.GetStreamCaps(at, &mut one, limits.as_mut_ptr().cast()).is_ok())
            {
                add(Described::given(one), limits[0].MinFrameInterval, limits[0].MaxFrameInterval);
            }
        }
        if count == 0
            && let Ok(every) = pin.EnumMediaTypes()
        {
            loop {
                let mut one = [std::ptr::null_mut()];
                if every.Next(&mut one, None) != S_OK {
                    break;
                }
                add(Described::given(one[0]), 0, 0);
            }
        }
    }
    all
}

/// `use_`: what the pin says that it is for.
fn pin(graph: &ICaptureGraphBuilder2, filter: &IBaseFilter, way: PIN_DIRECTION, use_: Option<&GUID>) -> Result<IPin> {
    // SAFETY: as in `make`.
    unsafe { graph.FindPin(filter, way, use_.map(std::ptr::from_ref), None, true, 0) }
}

/// Runs a camera that is in the graph until nobody wants its pictures any more.
fn film(graph: &IGraphBuilder, camera: &IBaseFilter, tray: &Arc<Tray>, runs: &dyn Fn()) -> Result<()> {
    let builder: ICaptureGraphBuilder2 = make(&CLSID_CaptureGraphBuilder2)?;
    let (catches, forgets): (IBaseFilter, IBaseFilter) = (make(&CLSID_SAMPLE_GRABBER)?, make(&CLSID_NULL_RENDERER)?);
    // SAFETY: as in `make`.
    unsafe {
        builder.SetFiltergraph(graph)?;
        for (filter, name) in [(&catches, w!("Eyeline")), (&forgets, w!("Nowhere"))] {
            graph.AddFilter(filter, name)?;
        }
        // Webcams have more than one way out. Cameras of programs do not say what theirs is for.
        let out = pin(&builder, camera, PINDIR_OUTPUT, Some(&PIN_CATEGORY_CAPTURE))
            .or_else(|_| pin(&builder, camera, PINDIR_OUTPUT, None))?;
        let grabber: ISampleGrabber = catches.cast()?;
        let into = pin(&builder, &catches, PINDIR_INPUT, None)?;
        let config = out.cast::<IAMStreamConfig>();
        let mut offers = offers(&out);
        loop {
            let modes: Vec<Mode> = offers.iter().map(|(_, mode)| *mode).collect();
            let (wanted, _) = offers.swap_remove(best(&modes).ok_or(E_FAIL)?);
            if let Ok(config) = &config {
                // When it does not take it, it may still take it in the next step.
                let _ = config.SetFormat(&wanted.0);
            }
            let only = AM_MEDIA_TYPE { majortype: MEDIATYPE_Video, subtype: wanted.0.subtype, ..Default::default() };
            grabber.set_media_type(&only).ok()?;
            // Some have their own mind about the speed or the size. What does not go at all is followed by the next best.
            let connected = graph.ConnectDirect(&out, &into, Some(&wanted.0));
            if connected.or_else(|_| graph.ConnectDirect(&out, &into, None)).is_ok() {
                break;
            }
        }
        let on = pin(&builder, &catches, PINDIR_OUTPUT, None)?;
        graph.ConnectDirect(&on, &pin(&builder, &forgets, PINDIR_INPUT, None)?, None)?;

        let mut agreed = Described::default();
        into.ConnectionMediaType(&mut agreed.0)?;
        let shape = agreed.shape().ok_or(E_FAIL)?;
        let catcher: ISampleGrabberCB = Catcher { tray: tray.clone(), shape: Mutex::new(shape) }.into();
        // 0: with everything that is known about the picture, and without another copy.
        grabber.set_callback(catcher.as_raw(), 0).ok()?;
        // Without a clock no picture waits for its time.
        graph.cast::<IMediaFilter>()?.SetSyncSource(None)?;

        let running = Graph(graph.cast()?);
        running.0.Run()?;
        // It may go on in the background until it runs, or say only then that another program has the camera.
        running.0.GetState(5000)?;
        runs();
        while !tray.wait(Duration::from_secs(3600)) {}
    }
    Ok(())
}

struct Graph(IMediaControl);

impl Drop for Graph {
    fn drop(&mut self) {
        // SAFETY: as in `make`. It waits for a picture that is just being caught, and that takes no longer than a copy.
        let _ = unsafe { self.0.Stop() };
    }
}

/// Windows calls it from a thread of its own with every picture.
#[implement(ISampleGrabberCB)]
struct Catcher {
    tray: Arc<Tray>,
    shape: Mutex<Shape>,
}

impl ISampleGrabberCB_Impl for Catcher_Impl {
    unsafe fn sample(&self, _: f64, sample: Ref<IMediaSample>) -> HRESULT {
        let Some(sample) = sample.as_ref() else { return S_OK };
        let mut shape = self.shape.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: the picture is ours to read until this returns, and it says how long it is.
        unsafe {
            // It says so only when they are another size from here on.
            if let Some(new) = sample.GetMediaType().ok().and_then(|new| Described::given(new)?.shape()) {
                *shape = new;
            }
            if let (Ok(at), length @ 1..) = (sample.GetPointer(), sample.GetActualDataLength()) {
                self.tray.put(*shape, std::slice::from_raw_parts(at, length as usize));
            }
        }
        S_OK
    }

    unsafe fn buffer(&self, _: f64, _: *mut u8, _: i32) -> HRESULT {
        S_OK
    }
}

#[cfg(test)]
mod tests;
