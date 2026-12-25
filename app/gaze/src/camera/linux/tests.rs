use super::super::tests::watch;
use super::*;
use crate::Picture;
use std::sync::mpsc::channel;
use std::thread;
use std::time::Instant;

#[test]
fn a_name_that_is_there_twice_is_told_once() {
    assert_eq!(tidy("Integrated Camera: Integrated C"), "Integrated Camera");
    assert_eq!(tidy("HD Pro Webcam C920"), "HD Pro Webcam C920");
    assert_eq!(tidy("Front: Wide"), "Front: Wide");
}

#[test]
fn a_camera_with_a_range_of_sizes_gets_one_that_it_has() {
    assert_eq!(within(1280, 2, 8192, 1), 1280);
    assert_eq!(within(720, 16, 480, 16), 480);
    assert_eq!(within(1280, 48, 4096, 32), 1264);
    assert_eq!(within(480, 600, 1200, 0), 600);
}

/// A folder as Linux has one for each camera, with the files that tell about it.
struct Plugged(PathBuf);

impl Plugged {
    fn new(name: &str, socket: &str, number: Option<&str>) -> Plugged {
        let top = std::env::temp_dir().join(format!("eyeline-camera-{}-{name}", std::process::id()));
        let part = top.join(socket).join(format!("{socket}:1.0"));
        fs::create_dir_all(part.join("video4linux/video0")).unwrap();
        fs::write(part.join("video4linux/video0/index"), "0\n").unwrap();
        fs::write(part.join("bInterfaceNumber"), "00\n").unwrap();
        fs::write(top.join(socket).join("idVendor"), "046d\n").unwrap();
        fs::write(top.join(socket).join("idProduct"), "0825\n").unwrap();
        if let Some(number) = number {
            fs::write(top.join(socket).join("serial"), number).unwrap();
        }
        Plugged(top)
    }

    fn node(&self, socket: &str) -> Node {
        let home = self.0.join(socket).join(format!("{socket}:1.0/video4linux/video0"));
        Node { file: "/dev/video0".into(), home, age: (1, 2, 3) }
    }
}

impl Drop for Plugged {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_webcam_is_known_again_in_another_socket() {
    let (one, two) = (Plugged::new("one", "1-1", Some("A1")), Plugged::new("two", "3-2", Some("A1")));
    let (here, there) = (one.node("1-1"), two.node("3-2"));
    assert_eq!(identity(&here, "Webcam"), "usb:046d:0825:A1:00:0");
    assert_eq!(identity(&here, "Webcam"), identity(&there, "Webcam"));
    // When both are there at once, this keeps them apart.
    assert_eq!((place(&here), place(&there)), ("1-1:1.0".into(), "3-2:1.0".into()));
    let other = Plugged::new("other", "1-1", None);
    assert_ne!(identity(&other.node("1-1"), "Webcam"), identity(&here, "Webcam"));
}

#[test]
fn a_camera_of_a_program_is_known_by_its_name() {
    let home = "/sys/devices/virtual/video4linux/video7".into();
    let node = Node { file: "/dev/video7".into(), home, age: (1, 2, 3) };
    assert!(node.is_virtual());
    assert_eq!(identity(&node, "OBS Virtual Camera"), "program:OBS Virtual Camera");
    assert_eq!(place(&node), "video7");
}

/// The camera that Linux has for testing. To get it: `sudo modprobe vivid n_devs=1 node_types=0x1`
fn vivid() -> (Files, String, PathBuf) {
    let mut files = Files::default();
    files.look();
    let it = files.known.iter().find(|known| known.node.home.to_string_lossy().contains("/vivid"));
    let it = it.expect("the module vivid is not loaded");
    let id = it.camera.as_ref().expect("it is not seen as a camera").id.clone();
    let file = it.node.file.clone();
    (files, id, file)
}

/// It shows eight bars side by side, and writes the time into the picture at the top left.
fn shows_its_bars(picture: &Picture) -> Result<(), String> {
    let Picture { width, height, rgb } = picture;
    let at = |x: usize, y: usize| <[u8; 3]>::try_from(&rgb[(y * width + x) * 3..][..3]).unwrap();
    for (bar, lights) in
        [[1, 1, 1], [1, 1, 0], [0, 1, 1], [0, 1, 0], [1, 0, 1], [1, 0, 0], [0, 0, 1], [0, 0, 0]].into_iter().enumerate()
    {
        let is = at(width * (2 * bar + 1) / 16, height * 9 / 10);
        let fits = is.iter().zip(lights).all(|(&is, light)| if light == 1 { is > 160 } else { is < 40 });
        if !fits {
            return Err(format!("bar {bar} is {is:?} and should have {lights:?}"));
        }
    }
    // Where nothing is written, a bar has one colour from top to bottom.
    let writing =
        |rows: std::ops::Range<usize>| rows.filter(|&y| (0..width / 9).any(|x| at(x, y) != at(x, height / 2))).count();
    let (above, below) = (writing(0..height / 4), writing(height * 3 / 4..*height));
    if above > 20 && below == 0 { Ok(()) } else { Err(format!("writing in {above} rows above and {below} below")) }
}

#[test]
#[ignore = "needs the module vivid and root"]
fn vivid_shows_its_bars_whatever_it_writes() {
    let (_, _, file) = vivid();
    let camera = device(&file).unwrap();
    let all = offers(&camera);
    let mut kinds: Vec<Kind> = Vec::new();
    all.iter().for_each(|offer| {
        if !kinds.contains(&offer.mode.kind) {
            kinds.push(offer.mode.kind)
        }
    });
    println!("{} ways, in {kinds:?}", all.len());
    for kind in kinds {
        let these: Vec<Offer> = all.iter().filter(|offer| offer.mode.kind == kind).copied().collect();
        let shape = order(&camera, &these).unwrap();
        assert_eq!((shape.kind, shape.width, shape.height), (kind, WIDTH, HEIGHT));
        let film = Film::begin(&camera).unwrap();
        let mut picture = None;
        for _ in 0..20 {
            film.next(|data| picture = shape.read(data)).unwrap();
            if picture.is_some() {
                break;
            }
        }
        let wrong = shows_its_bars(&picture.expect("no picture came"));
        assert_eq!(wrong, Ok(()), "{shape:?}");
        println!("{kind:?}: right");
    }
}

#[test]
#[ignore = "needs the module vivid and root"]
fn vivid_is_held_by_one_and_free_again_at_once() {
    let (mut files, id, _) = vivid();
    let (tell, told) = channel();
    let open = files.open(&id, Box::new(move |picture| _ = tell.send(picture))).unwrap();
    let picture = told.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(shows_its_bars(&picture), Ok(()));
    assert_eq!(files.open(&id, Box::new(|_| ())).err(), Some(Trouble::Missing), "two have it");
    assert_eq!(files.open("usb:none", Box::new(|_| ())).err(), Some(Trouble::Missing));
    drop(open);
    for _ in 0..5 {
        drop(files.open(&id, Box::new(|_| ())).unwrap());
    }
    watch(&mut files, &id, Duration::from_secs(3));
}

#[test]
#[ignore = "needs the module vivid and root"]
fn vivid_falls_silent_when_it_is_pulled_out() {
    let (mut files, id, _) = vivid();
    let (tell, told) = channel();
    let open = files.open(&id, Box::new(move |_| _ = tell.send(Instant::now()))).unwrap();
    told.recv_timeout(Duration::from_secs(2)).unwrap();
    let plug = |way: &str| fs::write(format!("/sys/bus/platform/drivers/vivid/{way}"), "vivid.0").unwrap();
    plug("unbind");
    thread::sleep(Duration::from_millis(500));
    let quiet = Instant::now() - Duration::from_millis(200);
    assert!(told.try_iter().all(|at| at < quiet), "pictures still come");
    assert!(files.list().iter().all(|camera| camera.id != id), "it is still in the list");
    let begun = Instant::now();
    drop(open);
    println!("closed in {:.0?}", begun.elapsed());
    assert!(begun.elapsed() < Duration::from_secs(1));
    assert_eq!(files.open(&id, Box::new(|_| ())).err(), Some(Trouble::Missing));
    // For the other tests.
    plug("bind");
    thread::sleep(Duration::from_millis(500));
    assert!(files.list().iter().any(|camera| camera.id == id), "it does not come back");
    assert!(files.open(&id, Box::new(|_| ())).is_ok());
}
