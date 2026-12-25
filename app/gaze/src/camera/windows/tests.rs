use super::super::tests::{shows_the_corners, watch, written};
use super::super::{Cameras, Open};
use super::*;
use crate::Picture;
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::Instant;
use windows::Win32::Media::MediaFoundation::CLSID_AviSplitter;
use windows_core::HSTRING;

#[test]
fn a_camera_that_only_a_program_has_is_told_as_such() {
    assert!(is_made_up(r"\\?\SWD#VCAMDEVAPI#0123#{e5323777-f976-4f5b-9b55-b94699c46e44}\global"));
    assert!(is_made_up(r"\\?\root#image#0000#{65e8773d-8f56-11d0-a3b9-00a0c9223196}\global"));
    assert!(!is_made_up(r"\\?\usb#vid_046d&pid_0825&mi_00#7&1&0&0000#{65e8773d-8f56-11d0-a3b9-00a0c9223196}\global"));
}

/// A film without sound in which every picture is the same, as Windows' own filters read it. They give pictures as a camera does.
struct Film(PathBuf);

impl Film {
    fn new(name: &str, shape: &Shape, letters: [u8; 4], bits: u16, picture: &[u8]) -> Film {
        let height = if shape.is_bottom_up || letters != [0; 4] { 1 } else { -1 } * shape.height as i32;
        let bitmap: Vec<u8> = [40_i32.to_le_bytes(), (shape.width as i32).to_le_bytes(), height.to_le_bytes()]
            .into_iter()
            .chain([
                (1 | u32::from(bits) << 16).to_le_bytes(),
                letters,
                (picture.len() as u32).to_le_bytes(),
                [0; 4],
                [0; 4],
                [0; 4],
                [0; 4],
            ])
            .flatten()
            .collect();
        let numbers = |all: &[u32]| all.iter().flat_map(|number| number.to_le_bytes()).collect::<Vec<u8>>();
        let part = |name: &[u8; 4], inside: &[u8]| {
            let mut all = [name.as_slice(), &(inside.len() as u32).to_le_bytes(), inside].concat();
            all.resize(all.len().next_multiple_of(2), 0);
            all
        };
        const COUNT: u32 = 20;
        let (wide, high, size) = (shape.width as u32, shape.height as u32, picture.len() as u32);
        // 30 pictures a second. 0x10: there is an index at the end.
        let main = numbers(&[33_333, 0, 0, 0x10, COUNT, 0, 1, size, wide, high, 0, 0, 0, 0]);
        let handler = if letters == [0; 4] { *b"DIB " } else { letters };
        let mut stream = [b"vids".as_slice(), &handler].concat();
        stream.extend(numbers(&[0, 0, 0, 1, 30, 0, COUNT, size, u32::MAX, 0, 0, wide | high << 16]));
        let stream = part(b"LIST", &[b"strl".as_slice(), &part(b"strh", &stream), &part(b"strf", &bitmap)].concat());
        let head = part(b"LIST", &[b"hdrl".as_slice(), &part(b"avih", &main), &stream].concat());
        let one = part(b"00db", picture);
        let film = part(b"LIST", &[b"movi".as_slice(), &one.repeat(COUNT as usize)].concat());
        let places =
            (0..COUNT).flat_map(|at| numbers(&[u32::from_le_bytes(*b"00db"), 0x10, 4 + at * one.len() as u32, size]));
        let index = part(b"idx1", &places.collect::<Vec<u8>>());
        let path = std::env::temp_dir().join(format!("eyeline-camera-{}-{name}.avi", std::process::id()));
        std::fs::write(&path, part(b"RIFF", &[b"AVI ".as_slice(), &head, &film, &index].concat())).unwrap();
        Film(path)
    }

    /// As a camera of a program: it does not say what its pictures are for, nor which sizes it has.
    fn open(&self, each: Each) -> std::result::Result<Box<dyn Open>, Trouble> {
        let path = HSTRING::from(self.0.as_os_str());
        let drive = move |tray: &Arc<Tray>, runs: &dyn Fn()| {
            let _com = Com::enter();
            let show = || -> Result<()> {
                let graph: IGraphBuilder = make(&CLSID_FilterGraph)?;
                let builder: ICaptureGraphBuilder2 = make(&CLSID_CaptureGraphBuilder2)?;
                let reads: IBaseFilter = make(&CLSID_AviSplitter)?;
                // SAFETY: as in `make`.
                unsafe {
                    builder.SetFiltergraph(&graph)?;
                    let file = graph.AddSourceFilter(&path, w!("File"))?;
                    graph.AddFilter(&reads, w!("Camera"))?;
                    let out = pin(&builder, &file, PINDIR_OUTPUT, None)?;
                    graph.ConnectDirect(&out, &pin(&builder, &reads, PINDIR_INPUT, None)?, None)?;
                }
                super::film(&graph, &reads, tray, runs)
            };
            show().map_err(|error| {
                println!("{error}");
                Trouble::Missing
            })
        };
        run(drive, each)
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn pictures_come_through_windows_the_right_way_up() {
    let shape = |kind, stride, is_bottom_up| Shape { kind, width: 640, height: 480, stride, is_bottom_up };
    let none = [0; 4];
    for (name, shape, letters, bits) in [
        ("up", shape(Kind::Bgr, 1920, true), none, 24),
        ("up-32", shape(Kind::Bgrx, 2560, true), none, 32),
        ("yuy2", shape(Kind::Yuyv, 1280, false), *b"YUY2", 16),
        ("uyvy", shape(Kind::Uyvy, 1280, false), *b"UYVY", 16),
        ("nv12", shape(Kind::Nv12, 640, false), *b"NV12", 12),
        ("i420", shape(Kind::I420, 640, false), *b"I420", 12),
        ("yv12", shape(Kind::Yv12, 640, false), *b"YV12", 12),
    ] {
        let film = Film::new(name, &shape, letters, bits, &written(&shape));
        let (tell, told) = channel();
        let open = film.open(Box::new(move |picture: Picture| _ = tell.send(picture)));
        let open = open.unwrap_or_else(|trouble| panic!("{name}: {trouble:?}"));
        let picture = told.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| panic!("{name}: no picture"));
        shows_the_corners(&picture, 640, 480).unwrap_or_else(|wrong| panic!("{name}: {wrong}"));
        let begun = Instant::now();
        drop(open);
        assert!(begun.elapsed() < Duration::from_millis(500), "{name}: closed in {:?}", begun.elapsed());
    }
}

#[test]
fn a_jpeg_comes_through_windows_as_it_is() {
    let shape = Shape { kind: Kind::Jpeg, width: 64, height: 48, stride: 64, is_bottom_up: false };
    let film = Film::new("jpeg", &shape, *b"MJPG", 24, include_bytes!("../small.jpg"));
    let (tell, told) = channel();
    let _open = film.open(Box::new(move |picture: Picture| _ = tell.send(picture))).unwrap();
    shows_the_corners(&told.recv_timeout(Duration::from_secs(5)).unwrap(), 64, 48).unwrap();
}

#[test]
fn a_camera_that_is_not_there_is_missing() {
    assert_eq!(Filters.open(r"\\?\usb#none", Box::new(|_| ())).err(), Some(Trouble::Missing));
}

/// As the program does it: once a second, from any thread, also from one that has windows.
#[test]
fn it_is_listed_from_any_thread() {
    let here = Filters.list();
    let elsewhere = std::thread::spawn(move || {
        // SAFETY: a thread of this test alone, made ready as one that has windows.
        let _ = unsafe { CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        let all = Filters.list();
        // SAFETY: the other half.
        unsafe { CoUninitialize() };
        all
    });
    assert_eq!(elsewhere.join().unwrap(), here);
    let many: Vec<_> =
        (0..4).map(|_| std::thread::spawn(|| (0..20).map(|_| Filters.list()).collect::<Vec<_>>())).collect();
    for all in many {
        assert!(all.join().unwrap().iter().all(|one| *one == here));
    }
}

/// The one that OBS brings. It shows a picture of its own while OBS does not run.
#[test]
#[ignore = "needs OBS"]
fn obs_is_a_camera() {
    let all = Filters.list();
    println!("{all:?}, and webcams are forbidden: {}", is_forbidden());
    let obs = all.iter().find(|camera| camera.name.contains("OBS")).expect("OBS is not in the list");
    assert!(obs.is_virtual);
    for _ in 0..10 {
        drop(Filters.open(&obs.id, Box::new(|_| ())).unwrap());
    }
    let two = Filters.open(&obs.id, Box::new(|_| ()));
    println!("two at once: {:?}", two.as_ref().err());
    watch(&mut Filters, &obs.id, Duration::from_secs(3));
}
