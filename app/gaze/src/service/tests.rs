use super::*;
use crate::fit::Sample;
use crate::reading::Eye;

type Each = Arc<Mutex<Box<dyn FnMut(Picture) + Send>>>;

/// Cameras that a test plugs in and pulls out. The picture says which one it comes from, and one of them shows nobody.
#[derive(Default)]
struct Desk {
    plugged: Vec<Camera>,
    /// The id of the camera that is open, and who wants its pictures.
    open: Option<(String, Each)>,
    opened: usize,
    refuses: bool,
}

struct Pretend(Arc<Mutex<Desk>>);
struct Closes(Arc<Mutex<Desk>>);

impl Open for Closes {}

impl Drop for Closes {
    fn drop(&mut self) {
        lock(&self.0).open = None;
    }
}

impl Cameras for Pretend {
    fn list(&mut self) -> Vec<Camera> {
        lock(&self.0).plugged.clone()
    }

    fn open(&mut self, id: &str, each: Box<dyn FnMut(Picture) + Send>) -> Result<Box<dyn Open>, Trouble> {
        let mut desk = lock(&self.0);
        if desk.refuses {
            return Err(Trouble::Refused);
        }
        if desk.plugged.iter().all(|one| one.id != id) {
            return Err(Trouble::Missing);
        }
        desk.opened += 1;
        desk.open = Some((id.into(), Arc::new(Mutex::new(each))));
        Ok(Box::new(Closes(self.0.clone())))
    }
}

struct Stage {
    desk: Arc<Mutex<Desk>>,
    gaze: Gaze,
    news: Receiver<News>,
    status: Status,
    all: Vec<News>,
    kept: PathBuf,
}

fn camera(id: &str, is_virtual: bool) -> Camera {
    Camera { id: id.into(), name: format!("Camera {id}"), is_virtual }
}

fn folder() -> PathBuf {
    use std::sync::atomic::AtomicUsize;
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let folder =
        std::env::temp_dir().join(format!("eyeline-gaze-{}-{}", std::process::id(), COUNT.fetch_add(1, SeqCst)));
    std::fs::create_dir_all(&folder).expect("a folder");
    folder
}

/// The eyes of a picture: its first two bytes say where they look, and the third how far they are open.
fn eyes(picture: &Picture, time: f64) -> Option<Reading> {
    let [x, y, open] = [picture.rgb[0], picture.rgb[1], picture.rgb[2]].map(|byte| f64::from(byte) / 255.0);
    (open > 0.0).then(|| looking([x, y], 0.3 * open, time))
}

fn looking([x, y]: Place, open: f64, time: f64) -> Reading {
    let eye = Eye { iris: [0.12 - 0.24 * x, 0.12 * y - 0.06], open };
    Reading { time, left: eye, right: eye, place: [0.5, 0.5], span: 0.11, ..Reading::default() }
}

fn picture([x, y]: Place, open: f64) -> Picture {
    let mut rgb = vec![0; 3 * 64 * 48];
    for (byte, value) in rgb.iter_mut().zip([x, y, open]) {
        *byte = (value * 255.0).round() as u8;
    }
    Picture { width: 64, height: 48, rgb }
}

impl Stage {
    fn new(plugged: &[Camera], chosen: Option<&str>, kept: PathBuf) -> Stage {
        let desk = Arc::new(Mutex::new(Desk { plugged: plugged.to_vec(), ..Desk::default() }));
        let (tell, news) = channel();
        let tell = Mutex::new(tell);
        let cameras = Pretend(desk.clone());
        let gaze = Gaze::with(
            Box::new(move || Box::new(cameras)),
            Box::new(|| Some(Box::new(eyes))),
            kept.clone(),
            chosen.map(Into::into),
            Arc::new(move |one| drop(lock(&tell).send(one))),
        );
        Stage { desk, gaze, news, status: Status::default(), all: Vec::new(), kept }
    }

    /// Shows a picture to whoever has the camera open.
    fn shows(&self, at: Place, open: f64) {
        let each = lock(&self.desk).open.as_ref().map(|(_, each)| each.clone());
        if let Some(each) = each {
            lock(&each)(picture(at, open));
        }
        std::thread::sleep(Duration::from_millis(28));
    }

    fn reads(&mut self) {
        while let Ok(one) = self.news.try_recv() {
            if let News::Status(status) = &one {
                self.status = status.clone();
            }
            self.all.push(one);
        }
    }

    /// Goes on with this until it is so.
    fn until(&mut self, what: &str, seconds: f64, does: impl Fn(&Stage), is_so: impl Fn(&Stage) -> bool) {
        let began = Instant::now();
        loop {
            self.reads();
            if is_so(self) {
                return;
            }
            assert!(began.elapsed().as_secs_f64() < seconds, "{what} waited in vain: {:?}", self.status);
            does(self);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn uses(&self) -> Option<&str> {
        self.status.used.as_deref()
    }
}

/// Learnt as if they had done the lesson: any will do.
fn fit() -> Fit {
    let at = [0.06, 0.35, 0.65, 0.94];
    let dots = at.iter().flat_map(|x| at.map(|y| [*x, y]));
    let samples: Vec<_> = dots
        .flat_map(|dot| (0..22).map(move |n| Sample { dot, reading: looking(dot, 0.3, f64::from(n) / 30.0) }))
        .collect();
    let mut fit = Fit::learn(&samples, 1.6).expect("it is learnt");
    fit.closed = Some(0.06);
    fit
}

fn known(kept: &Path, camera: &str) {
    let all = BTreeMap::from([(camera, fit())]);
    std::fs::write(kept, serde_json::to_vec(&all).expect("text")).expect("a file");
}

const SEES: fn(&Stage) -> bool = |stage| stage.status.sight == Sight::Sees;
const MIDDLE: fn(&Stage) = |stage| stage.shows([0.5, 0.5], 1.0);

#[test]
fn the_camera_is_off_until_somebody_wants_it_and_off_again_after() {
    let mut stage = Stage::new(&[camera("usb", false)], None, folder().join("eyes.json"));
    stage.gaze.order(Order::Look);
    stage.until("the list", 2.0, |_| {}, |stage| stage.status.cameras.len() == 1);
    assert_eq!((lock(&stage.desk).opened, stage.status.sight), (0, Sight::Off));
    stage.gaze.order(Order::Start);
    stage.until("the eyes", 2.0, MIDDLE, SEES);
    // Asked for again, it goes on as it is.
    stage.gaze.order(Order::Start);
    stage.until("a while", 2.0, MIDDLE, |stage| stage.news.try_recv().is_err());
    assert_eq!(lock(&stage.desk).opened, 1);
    stage.gaze.order(Order::Stop);
    stage.until("the end", 2.0, |_| {}, |stage| stage.status.sight == Sight::Off && !stage.status.is_on);
    assert!(lock(&stage.desk).open.is_none(), "its light is out");
}

#[test]
fn it_waits_for_a_camera_and_goes_on_by_itself() {
    let mut stage = Stage::new(&[], None, folder().join("eyes.json"));
    stage.gaze.order(Order::Start);
    stage.until("the word", 2.0, |_| {}, |stage| stage.status.sight == Sight::NoCamera && stage.status.is_on);
    lock(&stage.desk).plugged.push(camera("usb", false));
    stage.until("the new camera", 4.0, MIDDLE, SEES);
    assert_eq!(stage.uses(), Some("usb"));
}

#[test]
fn a_real_camera_comes_before_that_of_a_program_and_the_chosen_one_before_both() {
    let both = [camera("obs", true), camera("usb", false)];
    let mut stage = Stage::new(&both, None, folder().join("eyes.json"));
    stage.gaze.order(Order::Start);
    stage.until("the eyes", 2.0, MIDDLE, SEES);
    assert_eq!(stage.uses(), Some("usb"));
    let turn = stage.status.turn;
    stage.gaze.order(Order::Choose("obs".into()));
    stage.until("the other one", 2.0, MIDDLE, |stage| stage.uses() == Some("obs") && SEES(stage));
    assert!(stage.status.turn > turn, "a lesson by the first one is worth nothing now");
    let mut next = Stage::new(&both, Some("obs"), folder().join("eyes.json"));
    next.gaze.order(Order::Look);
    next.until("the chosen one", 2.0, |_| {}, |stage| stage.uses() == Some("obs"));
}

/// A webcam on a hub with too little power, on the first day: gone and back 58 times in a minute.
#[test]
fn a_camera_that_comes_and_goes_is_named_and_nothing_jumps() {
    let mut stage = Stage::new(&[camera("usb", false), camera("obs", true)], None, folder().join("eyes.json"));
    stage.gaze.order(Order::Start);
    stage.until("the eyes", 2.0, MIDDLE, SEES);
    let mut used = std::collections::BTreeSet::new();
    for _ in 0..3 {
        lock(&stage.desk).plugged.remove(0);
        std::thread::sleep(Duration::from_millis(620));
        lock(&stage.desk).plugged.insert(0, camera("usb", false));
        std::thread::sleep(Duration::from_millis(620));
        stage.reads();
        used.insert(stage.uses().map(str::to_owned));
    }
    assert_eq!(used.into_iter().collect::<Vec<_>>(), [Some("obs".to_owned())]);
    assert_eq!(stage.status.loose.as_deref(), Some("Camera usb"));
    stage.until("it to hold", 14.0, MIDDLE, |stage| stage.uses() == Some("usb") && SEES(stage));
    assert_eq!(stage.status.loose, None);
}

/// So quickly that the list of the system shows it all the time. Only its pictures end again and again.
#[test]
fn a_camera_that_is_always_listed_but_never_holds_gives_way_to_another() {
    let mut stage = Stage::new(&[camera("usb", false), camera("obs", true)], None, folder().join("eyes.json"));
    stage.gaze.order(Order::Start);
    let once = |stage: &Stage| {
        let is_usb = lock(&stage.desk).open.as_ref().is_some_and(|(id, _)| id == "usb");
        // The loose one shows something for a moment after it was opened, and the other one always.
        if !is_usb || !SEES(stage) {
            stage.shows([0.5, 0.5], 1.0);
        }
    };
    stage.until("its name", 20.0, once, |stage| stage.status.loose.as_deref() == Some("Camera usb"));
    stage.until("the other one", 3.0, once, |stage| stage.uses() == Some("obs"));
    let begun = Instant::now();
    stage.until("a while", 6.0, once, |_| begun.elapsed() > Duration::from_secs(4));
    assert_eq!(stage.uses(), Some("obs"), "it stays there");
}

#[test]
fn a_camera_that_stops_is_opened_again() {
    let mut stage = Stage::new(&[camera("usb", false)], None, folder().join("eyes.json"));
    stage.gaze.order(Order::Start);
    stage.until("the eyes", 2.0, MIDDLE, SEES);
    // The system still lists it, but nothing comes any more.
    let opened = lock(&stage.desk).opened;
    stage.until("another try", 5.0, |_| {}, |stage| lock(&stage.desk).opened > opened);
    stage.until("the eyes again", 3.0, MIDDLE, SEES);
}

#[test]
fn what_is_wrong_is_told() {
    let mut stage = Stage::new(&[camera("usb", false)], None, folder().join("eyes.json"));
    lock(&stage.desk).refuses = true;
    stage.gaze.order(Order::Start);
    stage.until("the word", 2.0, |_| {}, |stage| stage.status.sight == Sight::Refused);
    // They have allowed it meanwhile. It tries again by itself.
    lock(&stage.desk).refuses = false;
    stage.until("the eyes", 8.0, MIDDLE, SEES);
    stage.until("nobody there", 3.0, |stage| stage.shows([0.5, 0.5], 0.0), |stage| stage.status.sight == Sight::Blind);
    stage.until("the eyes again", 3.0, MIDDLE, SEES);

    let news: Tell<News> = Arc::new(|_| {});
    let unable = Gaze::new(Path::new("/nowhere"), Path::new("/nowhere"), Path::new("/nowhere/eyes"), None, news);
    unable.order(Order::Start);
    drop(unable);
}

#[test]
fn a_long_blink_clicks_where_they_looked_before() {
    let kept = folder().join("eyes.json");
    known(&kept, "usb");
    let mut stage = Stage::new(&[camera("usb", false)], None, kept);
    stage.gaze.order(Order::Start);
    let rests = |stage: &Stage| stage.all.iter().filter(|one| matches!(one, News::Rests(_))).count();
    stage.until("the place", 4.0, |stage| stage.shows([0.7, 0.3], 1.0), |stage| rests(stage) > 25);
    assert!(stage.status.knows && stage.status.knows_here);
    let begun = Instant::now();
    // The lids come down over the eyes, which then seem to look down.
    while begun.elapsed() < Duration::from_millis(600) {
        stage.shows([0.7, 0.9], 0.15);
    }
    let clicked =
        |stage: &Stage| stage.all.iter().find_map(|one| if let News::Clicks(at) = one { Some(*at) } else { None });
    stage.until("the click", 2.0, |stage| stage.shows([0.7, 0.3], 1.0), |stage| clicked(stage).is_some());
    assert!(stage.all.contains(&News::Armed));
    let [x, y] = clicked(&stage).expect("a click");
    assert!((x - 0.7).abs() < 0.06 && (y - 0.3).abs() < 0.08, "{x} {y}");
}

#[test]
fn what_it_learnt_belongs_to_one_camera_and_can_be_forgotten() {
    let kept = folder().join("eyes.json");
    known(&kept, "usb");
    let mut stage = Stage::new(&[camera("usb", false), camera("obs", true)], None, kept);
    stage.gaze.order(Order::Look);
    stage.until("the list", 2.0, |_| {}, |stage| stage.status.knows_here);
    stage.gaze.order(Order::Choose("obs".into()));
    stage.until("the other one", 2.0, |_| {}, |stage| stage.status.knows && !stage.status.knows_here);
    stage.gaze.order(Order::Choose("usb".into()));
    stage.until("the first one", 2.0, |_| {}, |stage| stage.status.knows_here);
    let before = std::fs::read(&stage.kept).expect("it is kept");
    stage.gaze.order(Order::Correct { guess: [0.5, 0.5], real: [0.6, 0.5], trust: 0.5 });
    stage.until("the better numbers", 4.0, |_| {}, |stage| std::fs::read(&stage.kept).is_ok_and(|now| now != before));
    stage.gaze.order(Order::Forget);
    stage.until("nothing", 2.0, |_| {}, |stage| !stage.status.knows && !stage.kept.exists());
}

#[test]
fn a_mirror_is_small_turned_round_and_only_for_who_wants_it() {
    let seen = small(&Picture { width: 4, height: 2, rgb: (0..24).collect() });
    assert_eq!((seen.width, seen.height), (4, 2));
    assert_eq!(&seen.rgb[..6], [9, 10, 11, 6, 7, 8]);
    let large = small(&Picture { width: 1280, height: 720, rgb: vec![7; 3 * 1280 * 720] });
    assert_eq!((large.width, large.height, large.rgb.len()), (320, 180, 3 * 320 * 180));

    let mut stage = Stage::new(&[camera("usb", false)], None, folder().join("eyes.json"));
    stage.gaze.order(Order::Start);
    stage.until("the eyes", 2.0, MIDDLE, SEES);
    let mirrors = |stage: &Stage| stage.all.iter().any(|one| matches!(one, News::Mirror(_)));
    assert!(!mirrors(&stage));
    stage.gaze.order(Order::Mirror(true));
    stage.until("the mirror", 2.0, MIDDLE, mirrors);
}
