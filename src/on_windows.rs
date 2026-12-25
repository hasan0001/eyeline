//! What only a real Windows computer can show. These run there, from the program that `cargo zigbuild --tests` makes:
//!
//!     eyeline-tests.exe on_windows --nocapture --test-threads=1            changes and shows nothing
//!     eyeline-tests.exe on_windows --ignored --nocapture --test-threads=1  looks at the screen and presses F24
//!
//! They keep no picture, and print names, numbers and times only.

use crate::apps;
use crate::hub::lock;
use crate::live::{Config, Live};
use crate::quiet::windows as desk;
use crate::token;
use std::collections::{BTreeMap, VecDeque};
use std::process::Command;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput,
    VK_F24,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

fn temp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("eyeline-{name}-{}", std::process::id()))
}

#[test]
fn a_secret_file_is_for_its_owner_alone_and_one_that_was_opened_is_not_trusted() {
    let dir = temp("secret");
    let file = dir.join("token");
    let first = token::kept_token(&file).unwrap();
    assert_eq!(token::kept_token(&file).unwrap(), first, "it is kept");
    let rules = |more: &[&str]| {
        let said = Command::new("icacls").arg(&file).args(more).output().unwrap();
        String::from_utf8_lossy(&said.stdout).into_owned()
    };
    let before = rules(&[]);
    println!("{before}");
    assert_eq!(before.matches("(F)").count(), 2, "only the owner and SYSTEM");
    // The number of the group with everybody in it is the same in every language.
    rules(&["/grant", "*S-1-1-0:(R)"]);
    assert_ne!(token::kept_token(&file).unwrap(), first, "others could read it, so there has to be a new one");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn programs_and_places_on_other_computers_are_not_opened() {
    let dir = temp("open");
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["run.exe", "run.bat", "run.ps1", "run.lnk", "run.exe ", "notes.txt"] {
        let _ = std::fs::write(dir.join(name), "x");
        let opens = apps::openable(&dir.join(name));
        println!("{name:?}: {opens:?}");
        assert_eq!(opens.is_ok(), name == "notes.txt", "{name}");
    }
    assert!(apps::openable(&dir).is_ok());
    assert!(apps::openable(std::path::Path::new(r"\\localhost\c$\Windows")).is_err());
    assert!(apps::openable(&dir.join("notes.txt:hidden")).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Go through a window, and say how many controls of each kind are in it.
fn look(name: &str, target: &crate::quiet::Target) -> (BTreeMap<String, u32>, u32) {
    let began = Instant::now();
    let mut roles = BTreeMap::<String, u32>::new();
    let (mut open, mut controls, mut usable) = (VecDeque::from_iter(desk::window_of(target)), 0, 0);
    while let Some(node) = open.pop_front().filter(|_| began.elapsed() < Duration::from_secs(3)) {
        controls += 1;
        *roles.entry(node.facts().map_or("gone".into(), |facts| facts.role)).or_default() += 1;
        usable += u32::from(node.can("AXPress") || node.settable("AXValue") || node.settable("AXSelected"));
        open.extend(node.children(""));
    }
    let (took, left, kind) = (began.elapsed().as_millis(), open.len(), target.kind);
    println!("{name} {kind:?}: {controls} controls, {usable} of them usable, {took} ms, {left} not looked at");
    (roles, controls)
}

#[test]
#[ignore = "looks at the open windows"]
fn every_open_window_has_an_app_and_tells_what_is_in_it() {
    desk::may_look().unwrap();
    println!("in front: {:?}", apps::keyboard_target().map(|app| (app.name, app.bundle_id)));
    println!("a password field has the keyboard: {}", apps::secure_input());
    let mut seen = Vec::new();
    for window in apps::windows().into_iter().filter(|w| !w.is_shell) {
        let app = apps::app_of(window.pid).unwrap();
        if seen.contains(&app.pid) {
            continue;
        }
        seen.push(app.pid);
        if apps::is_out_of_reach(app.pid) {
            println!("{}", desk::may_use(&app).unwrap_err());
            continue;
        }
        let target = desk::target(&app, None, desk::kind(&app)).unwrap();
        let (roles, controls) = look(&app.name, &target);
        println!("    {roles:?}");
        if target.kind.is_web() && controls < 60 {
            let began = Instant::now();
            desk::switch_tree(app.pid, target.kind, true);
            for wait in [200, 800, 2500] {
                sleep(Duration::from_millis(wait));
                let has = desk::has_page(&target);
                println!("  {} ms after it was asked for its page, which is there: {has}", began.elapsed().as_millis());
                look(&app.name, &target);
            }
        }
    }
}

/// What lies in a control, down to `deep` levels.
fn tree(node: &desk::Node, deep: usize, out: &mut Vec<String>) {
    let facts = node.facts().unwrap_or_default();
    let (role, label, f) = (facts.role, facts.label, facts.frame);
    let (value, open) = (facts.value.unwrap_or_default(), desk::is_open_box(node));
    let gap = "  ".repeat(out.first().map_or(0, |_| 6 - deep.min(6)));
    out.push(format!("{gap}{role} {label:?} {value:?} open {open} at {},{} {}x{}", f.x, f.y, f.w, f.h));
    if deep > 0 {
        node.children("").iter().take(12).for_each(|part| tree(part, deep - 1, out));
    }
}

/// A window of our own with nothing but a box that opens, which stays behind the others. It ends with the test.
fn with_a_box(then: impl FnOnce(HWND, HWND)) {
    let (tell, told) = std::sync::mpsc::channel();
    let show = move || unsafe {
        let make = |kind, words, style, (x, y, w, h), parent, id: isize| {
            let id = (id != 0).then_some(HMENU(id as *mut _));
            CreateWindowExW(WS_EX_NOACTIVATE, kind, words, style, x, y, w, h, parent, id, None, None).unwrap()
        };
        let window = make(w!("STATIC"), w!("A box to try"), WS_OVERLAPPEDWINDOW, (80, 80, 320, 260), None, 0);
        let style = WS_CHILD | WS_VISIBLE | WS_VSCROLL | WINDOW_STYLE(CBS_DROPDOWNLIST as u32);
        let colour = make(w!("COMBOBOX"), w!(""), style, (20, 20, 160, 200), Some(window), 8);
        for name in [w!("Red"), w!("Green"), w!("Blue")] {
            SendMessageW(colour, CB_ADDSTRING, None, Some(LPARAM(name.as_ptr() as isize)));
        }
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        tell.send((window.0 as isize, colour.0 as isize, GetCurrentThreadId())).unwrap();
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
        let _ = DestroyWindow(window);
    };
    let shown = std::thread::spawn(show);
    let (window, colour, thread) = told.recv_timeout(Duration::from_secs(5)).unwrap();
    then(HWND(window as *mut _), HWND(colour as *mut _));
    unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) }.unwrap();
    shown.join().unwrap();
}

#[test]
#[ignore = "opens a small window of its own"]
fn the_list_of_a_box_is_found_once_it_is_open() {
    with_a_box(|window, colour| {
        let node = |window| desk::Node::window(window).unwrap();
        let show = |what: &str| {
            let mut lines = Vec::new();
            tree(&node(colour), 3, &mut lines);
            println!("{what}\n  {}", lines.join("\n  "));
            for popup in apps::popups(std::process::id()) {
                let mut lines = Vec::new();
                tree(&node(popup), 2, &mut lines);
                println!("  a window of its own, {}:\n    {}", apps::class(popup), lines.join("\n    "));
            }
            let state = unsafe { SendMessageW(colour, CB_GETDROPPEDSTATE, None, None) }.0;
            println!("  Windows says it is open: {state}");
            state != 0
        };
        show("closed");
        let others = |node: &desk::Node| {
            let mut lines = Vec::new();
            tree(node, 5, &mut lines);
            lines.iter().filter(|line| line.contains("AXWindow") || line.contains("Taskbar")).count()
        };
        let pressed = node(colour).perform("AXPress");
        println!("asked to open: {pressed:?}");
        let mut was_open = false;
        for wait in [0, 100, 300, 1000] {
            sleep(Duration::from_millis(wait));
            was_open |= show(&format!("{wait} ms later"));
        }
        assert_eq!(others(&node(colour)), 0, "windows of other apps lie in the open box");
        let all = node(window);
        let mut lines = Vec::new();
        tree(&all, 5, &mut lines);
        println!("the whole window\n  {}", lines.join("\n  "));
        // The other way, without opening it.
        let choices = desk::choices(&node(colour));
        let set = desk::choose(&node(colour), 2);
        let chosen = unsafe { SendMessageW(colour, CB_GETCURSEL, None, None) }.0;
        println!("it offers {choices:?}; choosing the last: {set:?}, and chosen is number {chosen}");
        assert_eq!((choices.len(), chosen), (3, 2));
        assert!(was_open, "it never opened");
    });
}

#[test]
#[ignore = "looks at the screen, and keeps no picture"]
fn the_first_picture_comes_at_once_and_a_still_screen_gives_no_more() {
    let (monitor, screen) = crate::capture::display(0).unwrap();
    let seen = Arc::new(Mutex::new((None, 0u32, (0, 0), false)));
    let (put, began, mut kept, mut raw) = (seen.clone(), Instant::now(), None, Vec::new());
    let stream = crate::duplication::Stream::open(monitor.id().unwrap(), 30, move |picture| {
        let size = picture.read(&mut kept, &mut raw)?;
        let mut seen = lock(&put);
        seen.0.get_or_insert(began.elapsed());
        (seen.1, seen.2) = (seen.1 + 1, size);
        seen.3 |= raw.as_chunks::<4>().0.iter().any(|[r, g, b, _]| [*r, *g, *b] != [0; 3]);
        Ok(())
    });
    let stream = stream.unwrap_or_else(|no| match no {
        crate::duplication::No::Now(why) | crate::duplication::No::Ever(why) => panic!("{why}"),
    });
    println!("leave the mouse alone for three seconds");
    sleep(Duration::from_secs(3));
    let (first, count, size, shows) = *lock(&seen);
    println!("the first after {first:?}, {count} in three seconds, {size:?} of {screen:?}, end {:?}", stream.end());
    assert!(first.is_some_and(|first| first < Duration::from_secs(2)) && shows, "it is not all black");
    assert_eq!(size, (screen.width, screen.height));
}

#[test]
#[ignore = "looks at the screen, and keeps no video"]
fn the_video_begins_with_a_picture_to_start_from() {
    let live = Live::idle();
    let mut watch = live.watch();
    let path = temp("video").join("settings.json");
    let owner = crate::settings::Store::open(path.clone()).unwrap();
    let cfg = Config { monitor: 0, fps: 30, max_edge: 1920, bits_per_second: 6_000_000 };
    let began = Instant::now();
    let source = crate::live::Source::start(cfg, live.clone()).unwrap();
    let first = watch.next(Duration::from_secs(6), &owner);
    println!("ended: {:?}", source.end());
    let first = first.unwrap();
    println!("{} bytes of {}x{} after {:?}", first.data.len(), first.width, first.height, began.elapsed());
    assert!(first.key && first.data.starts_with(&[0, 0]));
    live.ask_key();
    source.repeat().unwrap();
    let mut keys = 0;
    while let Ok(unit) = watch.next(Duration::from_secs(1), &owner) {
        keys += u32::from(unit.key);
        if keys > 0 || began.elapsed() > Duration::from_secs(12) {
            break;
        }
    }
    println!("{} pictures, {} bytes", live.units.load(SeqCst), live.bytes.load(SeqCst));
    assert!(keys > 0, "another one to start from came when it was asked for");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// Send one event the way enigo does, or as another program would.
fn send(mark: usize, key: bool) {
    let press = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_F24, dwFlags: flags, dwExtraInfo: mark, ..Default::default() } },
    };
    let still = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx: 1, dwFlags: MOUSEEVENTF_MOVE, dwExtraInfo: mark, ..Default::default() },
        },
    };
    let events = if key { vec![press(Default::default()), press(KEYEVENTF_KEYUP)] } else { vec![still] };
    assert_eq!(unsafe { SendInput(&events, size_of::<INPUT>() as i32) }, events.len() as u32);
}

#[test]
#[ignore = "moves the pointer by one point and presses F24, which no app uses"]
fn what_the_agent_does_is_not_taken_for_the_owner() {
    println!("leave mouse and keyboard alone for five seconds");
    sleep(Duration::from_secs(2));
    let before = apps::presses();
    sleep(Duration::from_millis(300));
    for key in [false, true] {
        send(100, key);
    }
    sleep(Duration::from_millis(300));
    println!("ours, without a word before: {:?}, last used {:?} ago", apps::presses(), apps::hands_off());
    let quiet = apps::hands_off() > Duration::from_millis(500) && apps::presses() == before;
    // Another program, such as one that types texts for the owner, counts as they do.
    send(0, true);
    sleep(Duration::from_millis(300));
    println!("another program's: {:?}, last used {:?} ago", apps::presses(), apps::hands_off());
    assert!(quiet, "the mark does not arrive, so only the time tells ours apart");
    assert_ne!(apps::presses(), before);
}
