use super::modes::{Mode, best};
use super::pixels::{Kind, Shape};
use super::running::{Tray, run};
use super::{Cameras, Open, Trouble, here};
use crate::Picture;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const RED: [u8; 3] = [200, 40, 40];
const GREEN: [u8; 3] = [40, 180, 40];
const BLUE: [u8; 3] = [40, 40, 200];
const WHITE: [u8; 3] = [220, 220, 220];

/// Red at the top left, green beside it, blue below it, and white: whatever is turned round or mirrored shows.
pub fn corner(x: usize, y: usize, width: usize, height: usize) -> [u8; 3] {
    match (x < width / 2, y < height / 2) {
        (true, true) => RED,
        (false, true) => GREEN,
        (true, false) => BLUE,
        (false, false) => WHITE,
    }
}

/// The picture with the corners as a camera of this kind writes it.
pub fn written(shape: &Shape) -> Vec<u8> {
    let Shape { kind, width, height, stride, is_bottom_up } = *shape;
    let light = |[r, g, b]: [u8; 3]| (16.5 + (65.481 * f(r) + 128.553 * f(g) + 24.966 * f(b))) as u8;
    let blue = |[r, g, b]: [u8; 3]| (128.5 + (-37.797 * f(r) - 74.203 * f(g) + 112.0 * f(b))) as u8;
    let red = |[r, g, b]: [u8; 3]| (128.5 + (112.0 * f(r) - 93.786 * f(g) - 18.214 * f(b))) as u8;
    let at = |x, y| corner(x, y, width, height);
    let mut all = Vec::new();
    // What lies between the rows is never shown.
    let end = |all: &mut Vec<u8>, stride: usize| all.resize(all.len().next_multiple_of(stride), 77);
    match kind {
        Kind::Nv12 | Kind::Nv21 | Kind::I420 | Kind::Yv12 => {
            for y in 0..height {
                all.extend((0..width).map(|x| light(at(x, y))));
                end(&mut all, stride);
            }
            let rows = || (0..height).step_by(2);
            let row = |y| (0..width).step_by(2).map(move |x| at(x, y));
            if matches!(kind, Kind::Nv12 | Kind::Nv21) {
                for y in rows() {
                    let both = |colour| {
                        if kind == Kind::Nv12 { [blue(colour), red(colour)] } else { [red(colour), blue(colour)] }
                    };
                    all.extend(row(y).flat_map(both));
                    end(&mut all, stride);
                }
            } else {
                for is_blue in if kind == Kind::I420 { [true, false] } else { [false, true] } {
                    for y in rows() {
                        all.extend(row(y).map(|colour| if is_blue { blue(colour) } else { red(colour) }));
                        let gap = stride / 2 - width / 2;
                        all.extend(std::iter::repeat_n(77, gap));
                    }
                }
            }
        }
        _ => {
            for y in 0..height {
                let y = if is_bottom_up { height - 1 - y } else { y };
                for x in (0..width).step_by(2) {
                    let (one, two) = (at(x, y), at(x + 1, y));
                    let ([r, g, b], [s, h, c]) = (one, two);
                    all.extend_from_slice(&match kind {
                        Kind::Yuyv => vec![light(one), blue(one), light(two), red(one)],
                        Kind::Uyvy => vec![blue(one), light(one), red(one), light(two)],
                        Kind::Rgb => vec![r, g, b, s, h, c],
                        Kind::Bgr => vec![b, g, r, c, h, s],
                        Kind::Rgbx => vec![r, g, b, 9, s, h, c, 9],
                        _ => vec![b, g, r, 9, c, h, s, 9],
                    });
                }
                end(&mut all, stride);
            }
        }
    }
    all
}

fn f(value: u8) -> f64 {
    f64::from(value) / 255.0
}

/// Every corner has its colour, right up to where the next one begins.
pub fn shows_the_corners(picture: &Picture, width: usize, height: usize) -> Result<(), String> {
    if (picture.width, picture.height, picture.rgb.len()) != (width, height, width * height * 3) {
        return Err(format!("{} x {} with {} bytes", picture.width, picture.height, picture.rgb.len()));
    }
    let (left, up) = (width / 2, height / 2);
    for (x, y) in
        [0, left - 9, left + 8, width - 1].into_iter().flat_map(|x| [0, up - 1, up, height - 1].map(|y| (x, y)))
    {
        let (is, should) = (&picture.rgb[(y * width + x) * 3..][..3], corner(x, y, width, height));
        if is.iter().zip(should).any(|(&is, should)| is.abs_diff(should) > 12) {
            return Err(format!("at {x}, {y} it is {is:?} and should be {should:?}"));
        }
    }
    Ok(())
}

fn shape(kind: Kind, width: usize, height: usize, extra: usize) -> Shape {
    let bytes = match kind {
        Kind::Yuyv | Kind::Uyvy => 2,
        Kind::Rgb | Kind::Bgr => 3,
        Kind::Rgbx | Kind::Bgrx => 4,
        _ => 1,
    };
    Shape { kind, width, height, stride: width * bytes + extra, is_bottom_up: false }
}

const PLAIN: [Kind; 10] = [
    Kind::Yuyv,
    Kind::Uyvy,
    Kind::Nv12,
    Kind::Nv21,
    Kind::I420,
    Kind::Yv12,
    Kind::Rgb,
    Kind::Bgr,
    Kind::Rgbx,
    Kind::Bgrx,
];

#[test]
fn every_kind_of_camera_shows_the_same_picture() {
    for kind in PLAIN {
        for extra in [0, 32] {
            let shape = shape(kind, 64, 48, extra);
            let picture = shape.read(&written(&shape)).unwrap();
            shows_the_corners(&picture, 64, 48).unwrap_or_else(|wrong| panic!("{kind:?} with {extra} more: {wrong}"));
        }
    }
}

#[test]
fn a_bitmap_of_windows_is_turned_the_right_way_up() {
    for kind in [Kind::Bgr, Kind::Bgrx] {
        let shape = Shape { is_bottom_up: true, ..shape(kind, 64, 48, 4) };
        shows_the_corners(&shape.read(&written(&shape)).unwrap(), 64, 48).unwrap();
    }
}

const SMALL: &[u8] = include_bytes!("small.jpg");

#[test]
fn a_jpeg_is_read_and_says_its_size_itself() {
    let picture = shape(Kind::Jpeg, 1280, 720, 0).read(SMALL).unwrap();
    shows_the_corners(&picture, 64, 48).unwrap();
}

/// As most webcams send it.
fn without_tables(jpeg: &[u8]) -> Vec<u8> {
    let (mut out, mut at) = (jpeg[..2].to_vec(), 2);
    while jpeg[at + 1] != 0xda {
        let long = 2 + usize::from(u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]));
        if jpeg[at + 1] != 0xc4 {
            out.extend_from_slice(&jpeg[at..at + long]);
        }
        at += long;
    }
    out.extend_from_slice(&jpeg[at..]);
    out
}

#[test]
fn a_jpeg_that_leaves_out_its_tables_is_read_too() {
    let bare = without_tables(SMALL);
    assert!(bare.len() < SMALL.len() - 300, "the tables are still in it");
    shows_the_corners(&shape(Kind::Jpeg, 64, 48, 0).read(&bare).unwrap(), 64, 48).unwrap();
}

#[test]
fn a_broken_picture_never_ends_the_program() {
    for jpeg in [SMALL.to_vec(), without_tables(SMALL)] {
        for end in 0..jpeg.len() {
            let _ = shape(Kind::Jpeg, 64, 48, 0).read(&jpeg[..end]);
        }
        for at in 0..jpeg.len() {
            for wrong in [0, 0x7f, 0xff, jpeg[at] ^ 0x10] {
                let mut jpeg = jpeg.clone();
                jpeg[at] = wrong;
                if let Some(picture) = shape(Kind::Jpeg, 64, 48, 0).read(&jpeg) {
                    assert_eq!(picture.rgb.len(), picture.width * picture.height * 3);
                }
            }
        }
    }
    for kind in PLAIN {
        let shape = shape(kind, 64, 48, 0);
        let whole = written(&shape);
        assert_eq!(shape.read(&whole[..whole.len() - 1]), None, "{kind:?}: half a picture was shown");
        assert_eq!(shape.read(&[]), None);
        assert_eq!(Shape { width: 0, ..shape }.read(&whole), None);
        assert_eq!(Shape { height: 0, ..shape }.read(&whole), None);
    }
}

fn mode(kind: Kind, width: usize, height: usize, rate: f64) -> Mode {
    Mode { kind, width, height, rate }
}

fn chosen(modes: &[Mode]) -> Mode {
    modes[best(modes).unwrap()]
}

#[test]
fn a_webcam_is_used_at_full_speed_even_if_that_needs_jpeg() {
    let jpeg = mode(Kind::Jpeg, 1280, 720, 30.0);
    let modes = [
        mode(Kind::Yuyv, 640, 480, 30.0),
        mode(Kind::Yuyv, 1280, 720, 10.0),
        mode(Kind::Yuyv, 1920, 1080, 5.0),
        mode(Kind::Jpeg, 640, 480, 30.0),
        jpeg,
        mode(Kind::Jpeg, 1920, 1080, 30.0),
    ];
    assert_eq!(chosen(&modes), jpeg);
}

#[test]
fn what_loses_nothing_is_taken_when_it_is_as_quick() {
    let plain = mode(Kind::Nv12, 1280, 720, 29.97);
    assert_eq!(chosen(&[mode(Kind::Jpeg, 1280, 720, 30.0), plain, mode(Kind::Bgrx, 1280, 720, 30.0)]), plain);
}

#[test]
fn without_the_wanted_size_the_nearest_is_taken_that_is_wide_and_quick_enough() {
    let large = mode(Kind::Jpeg, 1920, 1080, 30.0);
    assert_eq!(chosen(&[mode(Kind::Yuyv, 320, 240, 30.0), mode(Kind::Yuyv, 640, 480, 30.0), large]), large);
    let old = mode(Kind::Yuyv, 640, 480, 30.0);
    assert_eq!(chosen(&[mode(Kind::Yuyv, 320, 240, 30.0), old, mode(Kind::Yuyv, 1280, 720, 7.5)]), old);
    let slow = mode(Kind::Yuyv, 1280, 720, 15.0);
    assert_eq!(chosen(&[slow, old]), slow);
    let huge = mode(Kind::Jpeg, 3840, 2160, 30.0);
    assert_eq!(chosen(&[huge, old]), old);
    assert_eq!(chosen(&[mode(Kind::Jpeg, 1280, 720, 60.0), mode(Kind::Jpeg, 1280, 720, 30.0)]).rate, 30.0);
}

#[test]
fn a_poor_camera_is_better_than_none() {
    let poor = mode(Kind::Yuyv, 320, 240, 30.0);
    assert_eq!(chosen(&[mode(Kind::Yuyv, 160, 120, 30.0), poor]), poor);
    assert_eq!(best(&[]), None);
    assert_eq!(best(&[mode(Kind::Yuyv, 0, 0, 30.0), mode(Kind::Yuyv, 640, 480, 0.0)]), None);
}

const DOT: Shape = Shape { kind: Kind::Rgb, width: 2, height: 1, stride: 6, is_bottom_up: false };

/// A camera that shows the numbers from 0 to 255, one every few milliseconds, until nobody wants them any more.
fn counts(tray: &Arc<Tray>, runs: &dyn Fn()) -> Result<(), Trouble> {
    runs();
    for number in 0..=255 {
        tray.put(DOT, &[number; 6]);
        if tray.wait(Duration::from_millis(4)) {
            break;
        }
    }
    Ok(())
}

#[test]
fn who_is_slower_than_the_camera_gets_the_newest_picture() {
    let (tell, told) = channel();
    let slow = move |picture: Picture| {
        let _ = tell.send(picture.rgb[0]);
        thread::sleep(Duration::from_millis(60));
    };
    let open = run(counts, Box::new(slow)).unwrap();
    thread::sleep(Duration::from_millis(500));
    drop(open);
    let seen: Vec<u8> = told.iter().collect();
    assert!((3..=10).contains(&seen.len()), "{seen:?}");
    // Were they kept, the second would be 1 and the third 2.
    assert!(seen.windows(2).skip(1).all(|two| two[1] > two[0] + 1), "{seen:?}");
}

#[test]
fn after_it_is_dropped_the_camera_is_off_and_no_picture_comes() {
    let (is_on, count) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicUsize::new(0)));
    let (theirs, counted) = (is_on.clone(), count.clone());
    let drive = move |tray: &Arc<Tray>, runs: &dyn Fn()| {
        let ended = counts(tray, runs);
        thread::sleep(Duration::from_millis(50));
        theirs.store(false, Ordering::SeqCst);
        ended
    };
    let each = move |_| _ = counted.fetch_add(1, Ordering::SeqCst);
    let open = run(drive, Box::new(each)).unwrap();
    thread::sleep(Duration::from_millis(100));
    drop(open);
    assert!(!is_on.load(Ordering::SeqCst), "it is still on, and cannot be opened again");
    thread::sleep(Duration::from_millis(20));
    let before = count.load(Ordering::SeqCst);
    assert!(before > 0);
    thread::sleep(Duration::from_millis(100));
    assert_eq!(count.load(Ordering::SeqCst), before);
}

#[test]
fn a_camera_that_hangs_holds_nobody_up() {
    let drive = |_: &Arc<Tray>, runs: &dyn Fn()| {
        runs();
        thread::sleep(Duration::from_secs(5));
        Ok(())
    };
    let open = run(drive, Box::new(|_| ())).unwrap();
    let begun = Instant::now();
    drop(open);
    assert!(begun.elapsed() < Duration::from_secs(1), "it took {:?}", begun.elapsed());
}

#[test]
fn it_can_be_dropped_by_the_one_who_gets_the_pictures() {
    let place: Arc<Mutex<Option<Box<dyn Open>>>> = Arc::default();
    let (tell, told) = channel();
    let inside = place.clone();
    let each = move |_: Picture| {
        if let Some(open) = inside.lock().unwrap().take() {
            let begun = Instant::now();
            drop(open);
            let _ = tell.send(begun.elapsed());
        }
    };
    *place.lock().unwrap() = Some(run(counts, Box::new(each)).unwrap());
    let took = told.recv_timeout(Duration::from_secs(3)).expect("it waits for itself");
    assert!(took < Duration::from_millis(500), "it took {took:?}");
}

#[test]
fn it_can_be_dropped_while_somebody_still_looks_at_a_picture() {
    let (tell, told) = channel();
    let each = move |_: Picture| {
        let _ = tell.send(());
        thread::sleep(Duration::from_secs(3));
    };
    let open = run(counts, Box::new(each)).unwrap();
    told.recv_timeout(Duration::from_secs(2)).unwrap();
    let begun = Instant::now();
    drop(open);
    assert!(begun.elapsed() < Duration::from_millis(500), "it took {:?}", begun.elapsed());
}

#[test]
fn a_camera_whose_pictures_nobody_can_use_goes_off() {
    let (tell, told) = channel();
    let drive = move |tray: &Arc<Tray>, runs: &dyn Fn()| {
        let ended = counts(tray, runs);
        let _ = tell.send(tray.is_closed());
        ended
    };
    let _open = run(drive, Box::new(|_| panic!("on purpose"))).unwrap();
    assert_eq!(told.recv_timeout(Duration::from_secs(3)), Ok(true));
}

#[test]
fn why_it_cannot_be_opened_is_told() {
    for trouble in [Trouble::Refused, Trouble::Missing] {
        let opened = run(move |_, _| Err(trouble), Box::new(|_| ()));
        assert_eq!(opened.err(), Some(trouble));
    }
}

#[test]
fn a_camera_that_is_pulled_out_only_falls_silent() {
    let (tell, told) = channel();
    let once = |tray: &Arc<Tray>, runs: &dyn Fn()| {
        runs();
        tray.put(DOT, &[1; 6]);
        Ok(())
    };
    let open = run(once, Box::new(move |picture: Picture| _ = tell.send(picture.rgb[0]))).unwrap();
    assert_eq!(told.recv_timeout(Duration::from_secs(2)), Ok(1));
    // Still there, and quiet: whoever listens is not told that it is over.
    let next = told.recv_timeout(Duration::from_millis(100));
    assert_eq!(next, Err(std::sync::mpsc::RecvTimeoutError::Timeout));
    let begun = Instant::now();
    drop(open);
    assert!(begun.elapsed() < Duration::from_millis(200));
}

/// Lists the cameras of this computer. With `EYELINE_CAMERA=ID` it opens that one for three seconds and tells about its pictures.
/// They are never shown or kept.
#[test]
#[ignore = "needs a camera"]
fn cameras_of_this_computer() {
    let mut cameras = here();
    for turn in 1..=3 {
        let begun = Instant::now();
        let all = cameras.list();
        println!("list {turn}: {} in {:.1} ms", all.len(), begun.elapsed().as_secs_f64() * 1e3);
        if turn == 3 {
            all.iter().for_each(|camera| println!("  {camera:?}"));
        }
    }
    let Ok(id) = std::env::var("EYELINE_CAMERA") else { return };
    watch(&mut *cameras, &id, Duration::from_secs(3));
}

/// Tells about the pictures of a camera.
pub fn watch(cameras: &mut dyn Cameras, id: &str, long: Duration) {
    struct Seen {
        after: Duration,
        width: usize,
        height: usize,
        bright: f64,
    }
    let begun = Instant::now();
    let (tell, told) = channel();
    let each = move |Picture { width, height, rgb }: Picture| {
        let after = begun.elapsed();
        let bright = rgb.iter().map(|&value| f64::from(value)).sum::<f64>() / rgb.len() as f64;
        let _ = tell.send(Seen { after, width, height, bright });
    };
    let open = match cameras.open(id, Box::new(each)) {
        Ok(open) => open,
        Err(trouble) => return println!("it cannot be opened: {trouble:?}, after {:.0?}", begun.elapsed()),
    };
    println!("open after {:.0?}", begun.elapsed());
    thread::sleep(long);
    let closing = Instant::now();
    drop(open);
    println!("closed in {:.0?}", closing.elapsed());
    let seen: Vec<Seen> = told.iter().collect();
    let (Some(first), Some(last)) = (seen.first(), seen.last()) else { return println!("no picture came") };
    let rate = (seen.len() - 1) as f64 / (last.after - first.after).as_secs_f64();
    let bright = seen.iter().map(|one| one.bright).sum::<f64>() / seen.len() as f64;
    println!("{} pictures, the first after {:.0?}, {rate:.1} a second", seen.len(), first.after);
    println!("{} x {}, average brightness {bright:.1} of 255", last.width, last.height);
}

/// How long it takes to read one picture. Only worth something in a release build.
#[test]
#[ignore = "measures"]
fn how_long_a_picture_takes() {
    for kind in PLAIN {
        let shape = shape(kind, 1280, 720, 0);
        let data = written(&shape);
        let begun = Instant::now();
        (0..100).for_each(|_| assert!(shape.read(std::hint::black_box(&data)).is_some()));
        println!("{kind:?}: {:.2} ms", begun.elapsed().as_secs_f64() * 10.0);
    }
}
