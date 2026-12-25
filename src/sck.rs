//! ScreenCaptureKit: the pictures of one display without the windows of one app, for the still pictures and the live
//! video, and the picture of one window that others may cover.

use crate::apps;
use crate::hub::lock;
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::{
    CVImageBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSArray, NSError, NSObject};
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotManager, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamDelegate,
    SCStreamOutput, SCStreamOutputType,
};
use std::sync::Mutex;
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

const APPLE_TIMEOUT: Duration = Duration::from_secs(5);
const SLOW: &str = "macOS did not answer the screen capture request in time";

/// Core Foundation and ScreenCaptureKit objects may be used from any thread as long as uses do not overlap.
pub struct Shared<T>(pub T);
unsafe impl<T> Send for Shared<T> {}

/// What the pictures are like.
pub struct Shape {
    pub size: (u32, u32),
    pub pixels: u32,
    pub fps: u32,
    /// How many pictures macOS keeps ready. One that is held on to is not free for the next.
    pub queue: isize,
}

type Take = Box<dyn Fn(CFRetained<CVImageBuffer>) -> Result<(), String> + Send + Sync>;

struct Tap {
    take: Take,
    /// The app to leave out, when it had no window yet as the stream opened. The stream shows it.
    absent: Option<&'static str>,
    end: Mutex<Option<Result<(), String>>>,
}

impl Tap {
    fn end(&self, how: Result<(), String>) {
        lock(&self.end).get_or_insert(how);
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "EyelineScreenOutput"]
    #[ivars = Tap]
    struct Output;

    unsafe impl NSObjectProtocol for Output {}

    unsafe impl SCStreamOutput for Output {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        unsafe fn output(&self, _: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            // A sample without an image only says that nothing changed.
            let Some(image) = (unsafe { sample.image_buffer() }).filter(|_| kind == SCStreamOutputType::Screen) else {
                return;
            };
            let tap = self.ivars();
            if lock(&tap.end).is_some() {
                return;
            }
            // Asked after the picture was taken: an app that is in it has its window by now.
            if tap.absent.is_some_and(apps::on_screen) {
                tap.end(Ok(()));
            } else if let Err(e) = (tap.take)(image) {
                tap.end(Err(e));
            }
        }
    }

    unsafe impl SCStreamDelegate for Output {
        #[unsafe(method(stream:didStopWithError:))]
        unsafe fn stopped(&self, _: &SCStream, error: &NSError) {
            self.ivars().end(Err(error.localizedDescription().to_string()));
        }
    }
);

/// A running recording. Dropping it stops it.
pub struct Stream {
    stream: Retained<SCStream>,
    output: Retained<Output>,
    _queue: DispatchRetained<DispatchQueue>,
}

impl Stream {
    /// Hand every new picture of display `id` to `take`, without the windows of the app `without`.
    pub fn open(
        id: u32,
        without: &'static str,
        shape: Shape,
        take: impl Fn(CFRetained<CVImageBuffer>) -> Result<(), String> + Send + Sync + 'static,
    ) -> Result<Stream, String> {
        let content = shareable_content()?;
        let displays = unsafe { content.displays() };
        let display =
            displays.iter().find(|d| unsafe { d.displayID() } == id).ok_or("macOS does not offer this display")?;
        let apps = unsafe { content.applications() };
        let hidden: Vec<_> = apps.iter().filter(|a| unsafe { a.bundleIdentifier() }.to_string() == without).collect();
        let absent = hidden.is_empty().then_some(without);
        let output = Output::alloc().set_ivars(Tap { take: Box::new(take), absent, end: Mutex::new(None) });
        let output: Retained<Output> = unsafe { msg_send![super(output), init] };
        let queue = DispatchQueue::new("eyeline.screen", DispatchQueueAttr::SERIAL);
        let stream = unsafe {
            // This holds for the app's later windows too, and when it is started again.
            let filter = SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
                SCContentFilter::alloc(),
                &display,
                &NSArray::from_retained_slice(&hidden),
                &NSArray::new(),
            );
            let config = SCStreamConfiguration::new();
            config.setWidth(shape.size.0 as usize);
            config.setHeight(shape.size.1 as usize);
            config.setPixelFormat(shape.pixels);
            config.setMinimumFrameInterval(CMTime::new(1, shape.fps as i32));
            config.setShowsCursor(true);
            config.setQueueDepth(shape.queue);
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                &filter,
                &config,
                Some(ProtocolObject::from_ref(&*output)),
            );
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    ProtocolObject::from_ref(&*output),
                    SCStreamOutputType::Screen,
                    Some(&queue),
                )
                .map_err(|e| e.localizedDescription().to_string())?;
            stream
        };
        // From here on, dropping it stops the recording, also one that macOS starts too late.
        let stream = Stream { stream, output, _queue: queue };
        wait_for(|done| unsafe { stream.stream.startCaptureWithCompletionHandler(Some(done)) })?;
        Ok(stream)
    }

    /// Set once no more pictures come: `Ok` when the app to leave out has appeared, and opening the stream again
    /// leaves it out.
    pub fn end(&self) -> Option<Result<(), String>> {
        lock(&self.output.ivars().end).clone()
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = wait_for(|done| unsafe { self.stream.stopCaptureWithCompletionHandler(Some(done)) });
    }
}

/// The window of the last picture. While steps go out it is looked at again and again, and asking macOS for all windows
/// takes longer than the picture itself.
struct Last {
    number: u32,
    size: (u32, u32),
    found: Instant,
    filter: Shared<Retained<SCContentFilter>>,
}

static LAST: Mutex<Option<Last>> = Mutex::new(None);
const KEPT: Duration = Duration::from_secs(2);

/// A picture of one window alone, `size` pixels large, whatever covers it.
pub fn window(number: u32, size: (u32, u32)) -> Result<CFRetained<CVImageBuffer>, String> {
    // Whoever else asks meanwhile finds none, so that nobody uses it twice at once.
    let same = |last: &Last| (last.number, last.size) == (number, size) && last.found.elapsed() < KEPT;
    let kept = lock(&LAST).take().filter(same);
    let is_kept = kept.is_some();
    let last = match kept {
        Some(last) => last,
        None => Last { number, size, found: Instant::now(), filter: Shared(filter_of(number)?) },
    };
    match picture(&last.filter.0, size) {
        Ok(image) => {
            *lock(&LAST) = Some(last);
            Ok(image)
        }
        Err(_) if is_kept => window(number, size),
        Err(why) => Err(why),
    }
}

fn filter_of(number: u32) -> Result<Retained<SCContentFilter>, String> {
    let content = shareable_content()?;
    let windows = unsafe { content.windows() };
    let window =
        windows.iter().find(|w| unsafe { w.windowID() } == number).ok_or("macOS does not offer this window")?;
    Ok(unsafe { SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &window) })
}

fn picture(filter: &SCContentFilter, size: (u32, u32)) -> Result<CFRetained<CVImageBuffer>, String> {
    let (tx, rx) = sync_channel(1);
    let done = RcBlock::new(move |sample: *mut CMSampleBuffer, error: *mut NSError| {
        let image = unsafe { sample.as_ref().and_then(|sample| sample.image_buffer()) }.map(Shared);
        let failed = || unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string());
        let _ = tx.try_send(image.ok_or_else(|| failed().unwrap_or_else(|| "macOS gave no picture of it".into())));
    });
    unsafe {
        let config = SCStreamConfiguration::new();
        config.setWidth(size.0 as usize);
        config.setHeight(size.1 as usize);
        config.setPixelFormat(kCVPixelFormatType_32BGRA);
        config.setShowsCursor(false);
        // Without its shadow the picture ends where the window ends, so that places in it can be clicked.
        config.setIgnoreShadowsSingleWindow(true);
        config.setShouldBeOpaque(true);
        SCScreenshotManager::captureSampleBufferWithFilter_configuration_completionHandler(
            filter,
            &config,
            Some(&done),
        );
    }
    rx.recv_timeout(APPLE_TIMEOUT).map_err(|_| SLOW.to_string())?.map(|image| image.0)
}

/// Copy the pixels out, from BGRA to RGBA, and say how wide and how high the picture is.
pub fn copy(image: &CVImageBuffer, raw: &mut Vec<u8>) -> (u32, u32) {
    let (width, height) = (CVPixelBufferGetWidth(image), CVPixelBufferGetHeight(image));
    raw.resize(width * height * 4, 0);
    unsafe { CVPixelBufferLockBaseAddress(image, CVPixelBufferLockFlags::ReadOnly) };
    let stride = CVPixelBufferGetBytesPerRow(image);
    let base = CVPixelBufferGetBaseAddress(image).cast::<u8>().cast_const();
    for (y, row) in raw.chunks_exact_mut(width * 4).enumerate() {
        // SAFETY: a locked buffer holds `height` rows of `stride` bytes, and a row at least `width` pixels.
        let from = unsafe { std::slice::from_raw_parts(base.add(y * stride), width * 4) };
        for (to, from) in row.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0) {
            *to = [from[2], from[1], from[0], from[3]];
        }
    }
    unsafe { CVPixelBufferUnlockBaseAddress(image, CVPixelBufferLockFlags::ReadOnly) };
    (width as u32, height as u32)
}

fn wait_for(call: impl FnOnce(&block2::DynBlock<dyn Fn(*mut NSError)>)) -> Result<(), String> {
    let (tx, rx) = sync_channel(1);
    let done = RcBlock::new(move |error: *mut NSError| {
        let _ = tx.try_send(unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string()));
    });
    call(&done);
    match rx.recv_timeout(APPLE_TIMEOUT) {
        Ok(None) => Ok(()),
        Ok(Some(e)) => Err(e),
        Err(_) => Err(SLOW.into()),
    }
}

fn shareable_content() -> Result<Retained<SCShareableContent>, String> {
    let (tx, rx) = sync_channel(1);
    let done = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
        let answer = unsafe { Retained::retain(content) }.map(Shared).ok_or_else(|| {
            unsafe { error.as_ref() }
                .map_or("macOS returned no screens to capture".to_string(), |e| e.localizedDescription().to_string())
        });
        let _ = tx.try_send(answer);
    });
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&done) };
    rx.recv_timeout(APPLE_TIMEOUT).map_err(|_| SLOW.to_string())?.map(|c| c.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    use std::thread::sleep;
    use std::time::Instant;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
    }

    const APP: &str = "dev.eyeline.test-window";
    /// A pink square in the bottom right corner of the main display that takes neither keys nor clicks.
    const WINDOW: &str = r#"
        import AppKit
        let screen = NSScreen.screens[0].frame
        let corner = NSRect(x: screen.maxX - 40, y: screen.minY, width: 40, height: 40)
        NSApplication.shared.setActivationPolicy(.accessory)
        let panel = NSPanel(
            contentRect: corner, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.backgroundColor = NSColor(srgbRed: 1, green: 0, blue: 1, alpha: 1)
        panel.level = .statusBar
        panel.ignoresMouseEvents = true
        panel.orderFrontRegardless()
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { exit(0) }
        NSApplication.shared.run()
    "#;

    fn build(app: &Path) {
        let programs = app.join("Contents/MacOS");
        std::fs::create_dir_all(&programs).unwrap();
        let plist = format!(
            "<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{APP}</string>\
             <key>CFBundleExecutable</key><string>window</string><key>LSUIElement</key><true/></dict></plist>"
        );
        std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
        let source = app.with_extension("swift");
        std::fs::write(&source, WINDOW).unwrap();
        assert!(Command::new("swiftc").arg("-o").arg(programs.join("window")).arg(source).status().unwrap().success());
    }

    /// Record the main display without `app`. Counts the pictures with a pink corner, and all of them.
    fn corner(app: &'static str) -> (Stream, Arc<[AtomicU32; 2]>) {
        let (monitor, screen) = crate::capture::display(0).unwrap();
        let size = (screen.width, screen.height);
        let shape = Shape { size, pixels: kCVPixelFormatType_32BGRA, fps: 30, queue: 3 };
        let seen = Arc::new([AtomicU32::new(0), AtomicU32::new(0)]);
        let count = seen.clone();
        let take = move |image: CFRetained<CVImageBuffer>| {
            let at = (size.1 as usize - 20) * CVPixelBufferGetBytesPerRow(&image) + (size.0 as usize - 20) * 4;
            let [b, g, r] = unsafe {
                CVPixelBufferLockBaseAddress(&image, CVPixelBufferLockFlags::ReadOnly);
                let pixel = CVPixelBufferGetBaseAddress(&image).cast::<u8>().add(at).cast::<[u8; 3]>().read();
                CVPixelBufferUnlockBaseAddress(&image, CVPixelBufferLockFlags::ReadOnly);
                pixel
            };
            count[0].fetch_add((b > 200 && g < 80 && r > 200) as u32, SeqCst);
            count[1].fetch_add(1, SeqCst);
            Ok(())
        };
        (Stream::open(monitor.id().unwrap(), app, shape, take).unwrap(), seen)
    }

    /// Run: cargo test a_window_alone -- --ignored --nocapture
    #[test]
    #[ignore = "takes pictures of a window that is open, and keeps none"]
    fn a_window_alone_has_a_picture_of_its_own_size() {
        use objc2_core_graphics::CGWindowListOption;
        let all = apps::windows(CGWindowListOption::OptionAll, 0).unwrap();
        for of in all.iter().filter(|w| w.layer == 0 && w.bounds.w > 300.0 && w.bounds.h > 300.0).take(6) {
            let size = (of.bounds.w.round() as u32, of.bounds.h.round() as u32);
            let (mut took, mut raw, mut half) = (Vec::new(), Vec::new(), Vec::new());
            for _ in 0..5 {
                let began = Instant::now();
                assert_eq!(window(of.number as u32, size).map(|image| copy(&image, &mut raw)), Ok(size));
                took.push(began.elapsed().as_millis());
            }
            // The smaller picture shows the same, not a part of it: each of its pixels is one of those there.
            let small = (size.0 / 2, size.1 / 2);
            assert_eq!(window(of.number as u32, small).map(|image| copy(&image, &mut half)), Ok(small));
            let pixel = |raw: &[u8], w: u32, x: u32, y: u32| i32::from(raw[((y * w + x) * 4 + 1) as usize]);
            let places = (1..19).flat_map(|i| (1..19).map(move |j| (small.0 * i / 19, small.1 * j / 19)));
            let far = |(x, y): &(u32, u32)| {
                let near = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| pixel(&raw, size.0, x * 2 + i, y * 2 + j));
                (pixel(&half, small.0, *x, *y) - near.iter().sum::<i32>() / 4).abs() > 24
            };
            assert!(places.filter(far).count() < 40, "the smaller picture shows something else");
            assert_eq!(raw[3], 255, "the corner is see-through");
            println!("{size:?} in {took:?} ms");
        }
    }

    /// Run: cargo test left_out -- --ignored
    #[test]
    #[ignore = "captures the real screen, and shows a tiny window in its corner three times for a second"]
    fn an_app_that_is_left_out_is_in_no_picture_even_when_it_starts_later() {
        assert!(unsafe { CGPreflightScreenCaptureAccess() }, "this terminal may not record the screen");
        let folder = crate::settings::tests::temp("left-out").with_file_name("");
        let app = folder.join("Window.app");
        build(&app);
        let show = || {
            assert!(Command::new("/usr/bin/open").args(["-g", "-n"]).arg(&app).status().unwrap().success());
            let began = Instant::now();
            while !apps::on_screen(APP) {
                assert!(began.elapsed() < Duration::from_secs(5), "the window did not come");
                sleep(Duration::from_millis(5));
            }
        };
        let gone = || {
            while apps::on_screen(APP) {
                sleep(Duration::from_millis(20));
            }
        };

        let (stream, seen) = corner("dev.eyeline.nobody");
        show();
        gone();
        assert!(seen[0].load(SeqCst) > 0, "the window is in no picture anyway, so this proves nothing");
        assert_eq!(stream.end(), None);
        drop(stream);

        let (stream, seen) = corner(APP);
        show();
        sleep(Duration::from_millis(100));
        assert_eq!(stream.end(), Some(Ok(())), "nobody noticed that the app came");
        assert_eq!(seen[0].load(SeqCst), 0, "a picture showed the app before the stream was opened again");
        drop(stream);
        let (stream, seen) = corner(APP);
        assert!(apps::on_screen(APP));
        gone();
        assert!(seen[1].load(SeqCst) > 0, "no picture came");

        // The same stream leaves it out when it is started again.
        show();
        gone();
        assert_eq!((stream.end(), seen[0].load(SeqCst)), (None, 0));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
