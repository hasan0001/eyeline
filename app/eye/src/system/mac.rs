//! The Mac, only for trying the program there: people on a Mac have the app in `bar`.

use super::{attributes, is_page, theme};
use crate::look::Taste;
use crate::panel::{Piece, Shown};
use crate::place::{Rect, Screen};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{ClassType, class, msg_send, msg_send_id};
use objc2_app_kit::{
    NSApplication, NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSEvent, NSImage, NSScreen, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWorkspace,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSUserDefaults, ns_string};
use parts::Tell;
use std::time::Duration;
use tiny_skia::Pixmap;
use winit::event_loop::{ActiveEventLoop, EventLoopBuilder};
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS, WindowAttributesExtMacOS};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// Above the menu bar, as the app in `bar`.
const LEVEL: isize = 25;
/// Above menus too: it shows where Eyeline acts.
const HAND_LEVEL: isize = 1000;

/// The menu lies above all the others.
pub const MENU_IS_BELOW: bool = false;

pub fn prepare<T>(builder: &mut EventLoopBuilder<T>) {
    // Without an icon in the Dock.
    builder.with_activation_policy(ActivationPolicy::Accessory).with_activate_ignoring_other_apps(false);
}

pub struct Pane {
    window: Window,
    view: Retained<NSView>,
    sheet: Retained<NSWindow>,
    piece: Piece,
    is_there: bool,
}

impl Pane {
    pub fn new(events: &ActiveEventLoop, piece: Piece, taste: Taste) -> Result<Pane, String> {
        let attributes = attributes(piece, taste).with_accepts_first_mouse(true).with_has_shadow(piece.is_plain());
        let window = events.create_window(attributes).map_err(|error| error.to_string())?;
        let handle = window.window_handle().map_err(|error| error.to_string())?.as_raw();
        let RawWindowHandle::AppKit(handle) = handle else { return Err("not a window of a Mac".into()) };
        // SAFETY: winit's handle points to the living view of this window, and we are on the main thread.
        let view = unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) }.ok_or("no view")?;
        let sheet = view.window().ok_or("no window")?;
        view.setWantsLayer(true);
        if !piece.is_plain() {
            sheet.setLevel(if piece == Piece::Hand { HAND_LEVEL } else { LEVEL });
            let everywhere = NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle;
            // SAFETY: plain settings of a living window, on the main thread.
            unsafe {
                sheet.setCollectionBehavior(everywhere);
                sheet.setBackgroundColor(Some(&NSColor::clearColor()));
            }
            sheet.setIgnoresMouseEvents(piece.is_only_seen());
            sheet.setOpaque(false);
        }
        Ok(Pane { window, view, sheet, piece, is_there: false })
    }

    pub fn window(&self) -> &Window {
        &self.window
    }

    /// The pixels of a point there.
    pub fn dots(&self, screen: &Screen) -> f64 {
        screen.dots
    }

    /// It has to be drawn again although it has not changed.
    pub fn is_stale(&self) -> bool {
        false
    }

    pub fn show(&mut self, picture: Option<Pixmap>, shown: &Shown) {
        let (x, y) = shown.screen.far((shown.rect.x, shown.rect.y));
        let size = NSSize::new(shown.rect.width, shown.rect.height);
        // The Mac counts from the bottom of its first screen.
        let mut inside = NSRect::new(NSPoint::new(x, first_height() - y - size.height), size);
        if self.piece.is_plain() {
            // SAFETY: only counts.
            inside = unsafe { self.sheet.frameRectForContentRect(inside) };
            if self.is_there {
                // It stays where the person has put it.
                let last = self.sheet.frame();
                inside.origin = NSPoint::new(last.origin.x, last.origin.y + last.size.height - inside.size.height);
            }
        }
        self.sheet.setFrame_display(inside, false);
        if let Some(image) = picture.and_then(|picture| image(&picture, shown.rect)) {
            // SAFETY: the layer of a view that wants one is there, and takes a picture as its contents.
            unsafe {
                let layer: Option<Retained<AnyObject>> = msg_send_id![&self.view, layer];
                if let Some(layer) = layer {
                    let _: () = msg_send![class!(CATransaction), begin];
                    let _: () = msg_send![class!(CATransaction), setDisableActions: true];
                    let _: () = msg_send![&layer, setContents: &*image];
                    let _: () = msg_send![class!(CATransaction), commit];
                }
            }
        }
        // SAFETY: plain settings of a living window, on the main thread.
        unsafe {
            self.sheet.setAlphaValue(f64::from(shown.opacity));
            if !self.is_there {
                self.is_there = true;
                self.sheet.orderFrontRegardless();
            }
        }
    }

    /// Above all others again.
    pub fn forward(&mut self) {
        // SAFETY: a plain call for a living window, on the main thread.
        unsafe { self.sheet.orderFrontRegardless() };
    }

    pub fn hide(&mut self) {
        self.is_there = false;
        self.sheet.orderOut(None);
    }

    /// False when it has to be tried again: the program has to come to the front before one of its windows gets the keys.
    pub fn take_keys(&mut self) -> bool {
        let Some(main) = MainThreadMarker::new() else { return true };
        let app = NSApplication::sharedApplication(main);
        self.window.set_ime_allowed(self.piece.takes_keys());
        if unsafe { app.isActive() } && self.sheet.isKeyWindow() {
            return true;
        }
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        self.sheet.makeKeyAndOrderFront(None);
        false
    }

    /// The system keeps what has been drawn.
    pub fn paint(&mut self) {}

    pub fn suit(&mut self, taste: Taste) {
        if self.piece.is_plain() {
            self.window.set_theme(Some(theme(taste)));
        }
    }
}

fn image(picture: &Pixmap, rect: Rect) -> Option<Retained<NSImage>> {
    let (width, height) = (picture.width() as isize, picture.height() as isize);
    // SAFETY: without planes of ours it makes its own, of just this size, and we fill them.
    unsafe {
        let new: Allocated<NSBitmapImageRep> = NSBitmapImageRep::alloc();
        let rep = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            new, std::ptr::null_mut(), width, height, 8, 4, true, false, NSDeviceRGBColorSpace, width * 4, 32)?;
        let pixels = rep.bitmapData();
        if pixels.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(picture.data().as_ptr(), pixels, picture.data().len());
        let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(rect.width, rect.height));
        image.addRepresentation(&rep);
        Some(image)
    }
}

fn first_height() -> f64 {
    let Some(main) = MainThreadMarker::new() else { return 0.0 };
    NSScreen::screens(main).iter().next().map_or(0.0, |screen| screen.frame().size.height)
}

pub fn screens(_: &ActiveEventLoop) -> Vec<Screen> {
    let Some(main) = MainThreadMarker::new() else { return Vec::new() };
    let first = first_height();
    let flipped = |rect: NSRect| {
        Rect::new(rect.origin.x, first - rect.origin.y - rect.size.height, rect.size.width, rect.size.height)
    };
    let screens = NSScreen::screens(main);
    let screen = |screen: &NSScreen| Screen {
        whole: flipped(screen.frame()),
        area: flipped(screen.visibleFrame()),
        unit: 1.0,
        dots: screen.backingScaleFactor(),
    };
    screens.iter().map(screen).collect()
}

/// Where the pointer is in the desktop.
pub fn pointer() -> Option<(f64, f64)> {
    let NSPoint { x, y } = unsafe { NSEvent::mouseLocation() };
    Some((x, first_height() - y))
}

/// Whether the click that has just been told comes from the engine and not from the person.
pub fn is_own_click() -> bool {
    false
}

pub fn taste() -> Taste {
    // SAFETY: plain questions to the system, on the main thread.
    unsafe {
        let style = NSUserDefaults::standardUserDefaults().stringForKey(ns_string!("AppleInterfaceStyle"));
        let work = NSWorkspace::sharedWorkspace();
        Taste {
            dark: style.is_some_and(|style| style.to_string() == "Dark"),
            contrast: work.accessibilityDisplayShouldIncreaseContrast(),
            opaque: work.accessibilityDisplayShouldReduceTransparency(),
            calm: work.accessibilityDisplayShouldReduceMotion(),
        }
    }
}

pub fn double_click() -> Duration {
    Duration::from_secs_f64(unsafe { NSEvent::doubleClickInterval() }.clamp(0.1, 2.0))
}

/// The program that is open already may come to the front, although the person has started this one.
pub fn let_the_other_forward() {}

/// Tells when screens or colours change. On a Mac one sees it at the next start, which is enough for trying.
pub fn watch(_: Tell<()>) {}

/// How high the main screen is, in centimetres.
pub fn height() -> Option<f64> {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayScreenSize(display: u32) -> NSSize;
    }
    // SAFETY: plain questions to the system, with its own number of the screen.
    Some(unsafe { CGDisplayScreenSize(CGMainDisplayID()) }.height / 10.0)
}

pub fn is_wayland() -> bool {
    false
}

/// Esc has to be told wherever the keyboard is, until this is called with None. For trying it is enough that the dark window has
/// the keyboard.
pub fn hold_escape(_: Option<Tell<()>>) {}

pub fn visit(site: &str) {
    if is_page(site) {
        open(site);
    }
}

pub fn camera_settings() {
    open("x-apple.systempreferences:com.apple.preference.security?Privacy_Camera");
}

fn open(place: &str) {
    let _ = std::process::Command::new("open").arg(place).spawn();
}
