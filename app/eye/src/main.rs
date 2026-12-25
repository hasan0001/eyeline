// Windows opens no black window beside the eye.
#![cfg_attr(windows, windows_subsystem = "windows")]

use eye::choices::{Kept, Store};
use eye::hand::{ENGINE, Following, PAUSE};
use eye::join::{Behind, Joined, Places, around, besides, eyes, permit, real};
use eye::state::News;
use eye::system::again;
use eye::windows::{Rest, run};
use eye::{pictures, pretend, strength};
use eye_gaze::service::Order;
use parts::Tell;
use std::fs::File;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

const USE: &str = "eyeline-eye                    shows the eye
eyeline-eye --try FOLDER       shows it without an AI, and keeps the choices in this folder
eyeline-eye --pictures FOLDER  writes pictures of all that it can show into this folder";

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let done = match words[..] {
        [] => show(),
        ["--try", folder] => run(Store::new(folder.into()), |tell| Rest { act: pretend::start(tell), hand: None }),
        ["--pictures", folder] => match pictures::write(Path::new(folder)) {
            Ok(names) => {
                names.iter().for_each(|name| println!("{name}"));
                Ok(())
            }
            Err(problem) => Err(format!("The pictures could not be written: {problem}")),
        },
        [strength::TRY, sound] => return strength::try_here(Path::new(sound)),
        _ => Err(USE.into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}

/// The eye of the person who has started it.
fn show() -> Result<(), String> {
    let folder = std::env::home_dir().ok_or("This person has no home folder.")?.join(".eyeline");
    let _ = std::fs::create_dir_all(&folder);
    // Two eyes would both listen and both click. The lock ends with the program, however it ends.
    let lock = File::create(folder.join("eye.lock")).map_err(|error| format!("{}: {error}", folder.display()))?;
    if lock.try_lock().is_err() {
        // The one that is open shows itself.
        return if again::call(&folder) { Ok(()) } else { Err("Eyeline is already open, but does not answer.".into()) };
    }
    let places = Places::here(&folder).ok_or("Eyeline does not find its own folder.")?;
    #[cfg(target_os = "linux")]
    if let Some(home) = std::env::home_dir() {
        let own = std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).filter(|data| data.is_absolute());
        let data = own.unwrap_or_else(|| home.join(".local/share"));
        if let Err(error) = eye::system::entry::enter(&places.eye, &data) {
            eprintln!("Eyeline will not be in the menu: {error}");
        }
    }
    let store = Store::new(folder);
    let kept = store.read();
    run(store, |tell| join(tell, kept, places))
}

/// The rest of the program behind the eye.
fn join(tell: Tell<News>, kept: Kept, places: Places) -> Rest {
    let hands = tell.clone();
    if let Err(error) = again::listen(&places.home, tell.clone()) {
        eprintln!("A second start will not bring this eye forward: {error}");
    }
    let home = places.home.clone();
    let token = move || std::fs::read_to_string(home.join("token")).ok();
    let hand = Following::new(ENGINE.into(), token, PAUSE, Arc::new(move |hand| hands(News::Hand(hand))));
    let mut eyes = eyes(&places, kept.camera, tell.clone());
    // The menu has to know which cameras there are, and whether it knows the person's eyes. None goes on because of that.
    eyes(Order::Look);
    let behind = Behind { make: real(places), permit: permit(), besides: besides(), around: around(), eyes };
    let joined = Joined::new(tell, kept.choices, behind);
    eye_sound::calls::watch(joined.others_listen());
    Rest { act: Box::new(move |act| joined.act(act)), hand: Some(hand) }
}
