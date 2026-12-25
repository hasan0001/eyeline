//! The whole service with a camera of this computer: `eyes-here LIBRARY MODELS SECONDS [CAMERA]`. It prints numbers and never a
//! picture. For whoever works on this, and for finding out why it does not work somewhere.

use eye_gaze::service::{Gaze, News, Order};
use std::path::Path;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let [library, models, seconds, more @ ..] = &words[..] else {
        return Err("eyes-here LIBRARY MODELS SECONDS [CAMERA]".into());
    };
    let (tell, news) = channel();
    let tell = Mutex::new(tell);
    let tell = Arc::new(move |one| drop(tell.lock().map(|tell| tell.send(one))));
    let kept = std::env::temp_dir().join("eyes-here.json");
    let gaze = Gaze::new(Path::new(library), Path::new(models), &kept, more.first().cloned(), tell);
    gaze.order(Order::Mirror(true));
    gaze.order(Order::Start);
    let (began, mut mirrors) = (Instant::now(), 0);
    let seconds = Duration::from_secs_f64(seconds.parse()?);
    while let Some(left) = seconds.checked_sub(began.elapsed()) {
        match news.recv_timeout(left) {
            Ok(News::Status(status)) => println!(
                "{:.2} s: {:?}, uses {:?} of {:?}, loose {:?}",
                began.elapsed().as_secs_f64(),
                status.sight,
                status.used,
                status.cameras.iter().map(|one| (&one.name, one.is_virtual)).collect::<Vec<_>>(),
                status.loose,
            ),
            Ok(News::Mirror(_)) => mirrors += 1,
            Ok(other) => println!("{:.2} s: {other:?}", began.elapsed().as_secs_f64()),
            Err(_) => break,
        }
    }
    let end = Instant::now();
    drop(gaze);
    println!("{mirrors} pictures for the mirror; closed after {:?}", end.elapsed());
    Ok(())
}
