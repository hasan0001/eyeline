//! Drives the real eyeline.exe from outside, as an AI does, on a real Windows computer. It opens a small window of its
//! own and acts only there; no app of the person is clicked or typed into, and their settings are not touched.
//!
//!     eyeline-try.exe                 in the background only: the person can go on working
//!     eyeline-try.exe "Google Chrome" the same, and counts and times the controls of these apps
//!     eyeline-try.exe --busy          also while all cores are at work, as when a video is rendered, for some seconds
//!     eyeline-try.exe --web           also in a page of its own in Microsoft Edge, if that is not open; it comes to the
//!                                     front once, as it starts
//!     eyeline-try.exe --real          also with the real mouse and keyboard, in its own window; hands off meanwhile
//!     eyeline-try.exe --apps          also starts the calculator and opens a folder and a text, and leaves them open
//!
//! eyeline.exe has to lie beside it. Without `--real` every action is one that may not use the real mouse or keyboard.
//! It prints names of kinds, numbers and times, and nothing of what an app of the person shows.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    match &words[..] {
        [what, log] if what == "window" => sample::show(log),
        _ => std::process::exit(checks::run(&words)),
    }
}

/// A window with one of each control. It writes down what happens to them.
#[cfg(windows)]
mod sample {
    use std::io::Write;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::{Mutex, OnceLock};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{HSTRING, PCWSTR, w};

    pub const TITLE: &str = "A window to try Eyeline on";
    pub const SECRET: &str = "hunter2";
    static LOG: OnceLock<String> = OnceLock::new();
    /// The controls say that they change also while they are made.
    static OPEN: AtomicBool = AtomicBool::new(false);
    /// The last that was written down of what only the control itself knows.
    static LAST: Mutex<[isize; 4]> = Mutex::new([0, -1, 0, 0]);

    const NAME: usize = 1;
    const NOTES: usize = 2;
    const PASSWORD: usize = 3;
    const PRESS: usize = 4;
    const TICK: usize = 5;
    const LIST: usize = 6;
    const OFF: usize = 7;
    const COLOUR: usize = 8;
    const SAVE: usize = 101;
    const GREYED: usize = 102;

    fn log(line: &str) {
        let file = std::fs::OpenOptions::new().append(true).create(true).open(LOG.get().map_or("", |s| s.as_str()));
        let _ = file.and_then(|mut file| writeln!(file, "{line}"));
    }

    fn text(window: HWND) -> String {
        let mut text = [0u16; 512];
        let length = unsafe { GetWindowTextW(window, &mut text) };
        String::from_utf16_lossy(&text[..length as usize])
    }

    extern "system" fn hear(window: HWND, message: u32, first: WPARAM, second: LPARAM) -> LRESULT {
        match message {
            WM_COMMAND if OPEN.load(SeqCst) => {
                let (id, what) = (first.0 & 0xffff, (first.0 >> 16) as u32);
                let control = HWND(second.0 as *mut _);
                match (id, what) {
                    (NAME, EN_CHANGE) => log(&format!("name={}", text(control))),
                    (NOTES, EN_CHANGE) => log(&format!("notes={}", text(control).replace("\r\n", "|"))),
                    (PASSWORD, EN_CHANGE) => log("the password was changed"),
                    (COLOUR, CBN_SELCHANGE) => {
                        let row = unsafe { SendMessageW(control, CB_GETCURSEL, None, None) }.0;
                        log(&format!("told of colour {row}"));
                    }
                    (PRESS, BN_CLICKED) => log("pressed"),
                    (TICK, BN_CLICKED) => log("ticked"),
                    (OFF, _) => log("the greyed out button was pressed"),
                    (LIST, LBN_SELCHANGE) => {
                        let row = unsafe { SendMessageW(control, LB_GETCURSEL, None, None) }.0;
                        log(&format!("told of row {row}"));
                    }
                    (SAVE, _) => log("saved"),
                    (GREYED, _) => log("the greyed out command ran"),
                    _ => {}
                }
                LRESULT(0)
            }
            // What the controls do not say by themselves.
            WM_TIMER => {
                let ask = |id: usize, what: u32| {
                    let control = unsafe { GetDlgItem(Some(window), id as i32) };
                    control.map_or(-9, |control| unsafe { SendMessageW(control, what, None, None) }.0)
                };
                let password = unsafe { GetDlgItem(Some(window), PASSWORD as i32) }.map(text).unwrap_or_default();
                let other = isize::from(password != SECRET);
                let front = isize::from(unsafe { GetForegroundWindow() } == window);
                let now = [ask(LIST, LB_GETTOPINDEX), ask(LIST, LB_GETCURSEL), other, front];
                let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
                for ((now, last), name) in
                    now.iter().zip(&mut *last).zip(["top", "chosen", "another password", "in front"])
                {
                    if now != last {
                        *last = *now;
                        log(&format!("{name}={now}"));
                    }
                }
                LRESULT(0)
            }
            // It can also become the active one of its own program only, behind the window that the person uses.
            WM_ACTIVATE if first.0 & 0xffff != 0 => {
                let front = unsafe { GetForegroundWindow() } == window;
                let when = if OPEN.load(SeqCst) { "later" } else { "while it opened" };
                log(&format!("active {when}, in front: {front}"));
                unsafe { DefWindowProcW(window, message, first, second) }
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(window, message, first, second) },
        }
    }

    pub fn show(to: &str) {
        let _ = LOG.set(to.to_string());
        let show = || -> windows::core::Result<()> {
            unsafe {
                let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                let class = w!("EyelineSample");
                let about = WNDCLASSW { lpfnWndProc: Some(hear), lpszClassName: class, ..Default::default() };
                RegisterClassW(&about);
                let (bar, file) = (CreateMenu()?, CreatePopupMenu()?);
                AppendMenuW(file, MF_STRING, SAVE, w!("&Save\tCtrl+S"))?;
                AppendMenuW(file, MF_STRING | MF_GRAYED, GREYED, w!("&Greyed\tCtrl+G"))?;
                AppendMenuW(bar, MF_POPUP, file.0 as usize, w!("&File"))?;
                let window = CreateWindowExW(
                    WS_EX_NOACTIVATE,
                    class,
                    &HSTRING::from(TITLE),
                    WS_OVERLAPPEDWINDOW,
                    60,
                    60,
                    560,
                    560,
                    None,
                    Some(bar),
                    None,
                    None,
                )?;
                let add = |kind: PCWSTR, words: &str, style: i32, id: usize, (x, y, w, h): (i32, i32, i32, i32)| {
                    let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style as u32);
                    let (words, id) = (HSTRING::from(words), HMENU(id as *mut _));
                    CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        kind,
                        &words,
                        style,
                        x,
                        y,
                        w,
                        h,
                        Some(window),
                        Some(id),
                        None,
                        None,
                    )
                };
                let border = WS_BORDER.0 as i32 | WS_TABSTOP.0 as i32;
                let (edit, button, words) = (w!("EDIT"), w!("BUTTON"), w!("STATIC"));
                add(words, "Name", 0, 0, (10, 10, 100, 20))?;
                add(edit, "", border | ES_AUTOHSCROLL, NAME, (120, 10, 300, 24))?;
                add(words, "Notes", 0, 0, (10, 45, 100, 20))?;
                add(edit, "", border | ES_MULTILINE | ES_WANTRETURN, NOTES, (120, 45, 300, 80))?;
                add(words, "Password", 0, 0, (10, 135, 100, 20))?;
                add(edit, SECRET, border | ES_PASSWORD, PASSWORD, (120, 135, 300, 24))?;
                add(button, "Press me", WS_TABSTOP.0 as i32, PRESS, (120, 170, 120, 30))?;
                add(button, "Not now", WS_DISABLED.0 as i32, OFF, (260, 170, 120, 30))?;
                add(button, "Tick me", WS_TABSTOP.0 as i32 | BS_AUTOCHECKBOX, TICK, (120, 210, 160, 24))?;
                let kinds = border | WS_VSCROLL.0 as i32 | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT;
                let colour = border | WS_VSCROLL.0 as i32 | CBS_DROPDOWNLIST;
                let colour = add(w!("COMBOBOX"), "", colour, COLOUR, (430, 10, 100, 200))?;
                for name in ["Red", "Green", "Blue"] {
                    let name = HSTRING::from(name);
                    SendMessageW(colour, CB_ADDSTRING, None, Some(LPARAM(name.as_ptr() as isize)));
                }
                let list = add(w!("LISTBOX"), "", kinds, LIST, (120, 245, 300, 200))?;
                for i in 1..=200 {
                    let row = HSTRING::from(format!("Row {i}"));
                    SendMessageW(list, LB_ADDSTRING, None, Some(LPARAM(row.as_ptr() as isize)));
                }
                SetTimer(Some(window), 1, 30, None);
                // Without being asked it does not take the keyboard from the person.
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                SetWindowLongPtrW(window, GWL_EXSTYLE, 0);
                OPEN.store(true, SeqCst);
                let front = GetForegroundWindow() == window;
                log("open");
                log(&format!("in front right after it opened: {front}"));
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                Ok(())
            }
        };
        if let Err(e) = show() {
            log(&format!("no window: {e}"));
        }
    }
}

#[cfg(windows)]
mod checks {
    use super::sample::{SECRET, TITLE};
    use serde_json::{Value, json};
    use std::collections::BTreeMap;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::thread::sleep;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{CloseHandle, HANDLE, POINT};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows::Win32::System::Threading::{
        CreateProcessW, GetCurrentThread, GetThreadDescription, OpenThread, PROCESS_INFORMATION, STARTF_USESHOWWINDOW,
        STARTUPINFOW, THREAD_QUERY_LIMITED_INFORMATION, TerminateProcess,
    };
    use windows::Win32::System::WindowsProgramming::QueryThreadCycleTime;
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, SW_SHOWNOACTIVATE};
    use windows::core::PWSTR;

    const TOKEN: &str = "a-token-for-this-try-only";
    const APP: &str = "Sample.exe";
    /// Its name says that it belongs to Eyeline.
    const OURS: &str = "eyeline-sample.exe";
    /// Another app, for a second task.
    const OTHER: &str = "Other.exe";

    /// Everything that this starts and writes, gone at the end.
    struct Stage {
        dir: PathBuf,
        port: u16,
        children: Vec<Child>,
        /// A browser that was started with a home of its own.
        browser: Option<isize>,
    }

    impl Drop for Stage {
        fn drop(&mut self) {
            if let Some(browser) = self.browser.take() {
                let _ = unsafe { TerminateProcess(HANDLE(browser as *mut _), 0) };
                sleep(Duration::from_secs(1));
            }
            for child in &mut self.children {
                let _ = child.kill();
                let _ = child.wait();
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    type Told = Result<String, String>;

    fn text(e: impl std::fmt::Display) -> String {
        e.to_string()
    }

    /// A line that arrives whole, whatever the terminal makes of other letters.
    fn say(line: &str) {
        let plain: String =
            line.chars().map(|c| if c.is_ascii() { c.into() } else { c.escape_unicode().to_string() }).collect();
        println!("{plain}");
    }

    /// What must stay as it is while something is done in the background: the window in front and the pointer.
    fn persons() -> (isize, (i32, i32)) {
        let mut at = POINT::default();
        let _ = unsafe { GetCursorPos(&mut at) };
        (unsafe { GetForegroundWindow() }.0 as isize, (at.x, at.y))
    }

    impl Stage {
        fn new() -> Result<Stage, String> {
            let me = std::env::current_exe().map_err(text)?;
            let engine = me.with_file_name("eyeline.exe");
            let dir = std::env::temp_dir().join(format!("sample-{}", std::process::id()));
            std::fs::create_dir_all(dir.join(".eyeline")).map_err(text)?;
            let port = TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(text)?.port();
            let mut stage = Stage { dir, port, children: Vec::new(), browser: None };
            let mut start = Command::new(&engine);
            start.env("USERPROFILE", &stage.dir).env("EYELINE_TRACE", "1");
            start.args(["--background", "--allow-input", "--token", TOKEN, "--port", &port.to_string()]);
            let trace = std::fs::File::create(stage.dir.join("trace")).map_err(text)?;
            start.stdin(Stdio::null()).stdout(Stdio::null()).stderr(trace);
            stage.children.push(start.spawn().map_err(|e| format!("{}: {e}", engine.display()))?);
            for name in [APP, OURS, OTHER] {
                std::fs::copy(&me, stage.dir.join(name)).map_err(text)?;
                let mut show = Command::new(stage.dir.join(name));
                show.arg("window").arg(stage.log(name)).stdin(Stdio::null()).stdout(Stdio::null());
                stage.children.push(show.spawn().map_err(text)?);
            }
            let began = Instant::now();
            while stage.ask("GET", "/health", "").is_err()
                || !stage.happened(APP, "open")
                || !stage.happened(OURS, "open")
                || !stage.happened(OTHER, "open")
            {
                if began.elapsed() > Duration::from_secs(10) {
                    return Err("the engine or the window did not start in ten seconds".into());
                }
                sleep(Duration::from_millis(20));
            }
            println!("the engine and the windows were ready after {} ms", began.elapsed().as_millis());
            Ok(stage)
        }

        fn log(&self, name: &str) -> PathBuf {
            self.dir.join(format!("{name}.log"))
        }

        fn lines(&self, name: &str) -> Vec<String> {
            let all = std::fs::read_to_string(self.log(name)).unwrap_or_default();
            all.lines().map(str::to_string).collect()
        }

        fn happened(&self, name: &str, what: &str) -> bool {
            self.lines(name).iter().any(|line| line == what)
        }

        fn comes(&self, what: impl Fn(&str) -> bool) -> Result<String, String> {
            let began = Instant::now();
            loop {
                if let Some(line) = self.lines(APP).into_iter().rev().find(|line| what(line)) {
                    return Ok(line);
                }
                if began.elapsed() > Duration::from_secs(2) {
                    return Err(format!("it did not arrive; the window wrote {:?}", self.lines(APP)));
                }
                sleep(Duration::from_millis(20));
            }
        }

        /// The status of the answer, its heads and its body.
        fn ask(&self, method: &str, path: &str, body: &str) -> std::io::Result<(u16, String, Vec<u8>)> {
            let mut to = TcpStream::connect(("127.0.0.1", self.port))?;
            to.set_read_timeout(Some(Duration::from_secs(40)))?;
            let port = self.port;
            write!(
                to,
                "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {TOKEN}\r\nX-Eyeline-Session: eye-try\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )?;
            let mut all = Vec::new();
            to.read_to_end(&mut all)?;
            let end = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(all.len());
            let head = String::from_utf8_lossy(&all[..end]).into_owned();
            let status = head.split(' ').nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
            Ok((status, head, all.split_off((end + 4).min(all.len()))))
        }

        fn elements(&self, app: &str) -> Result<Vec<Value>, String> {
            let app: String = app.bytes().map(|b| format!("%{b:02X}")).collect();
            let (status, _, body) = self.ask("GET", &format!("/elements?app={app}"), "").map_err(text)?;
            let told: Value = serde_json::from_slice(&body).map_err(text)?;
            match told["elements"].as_array() {
                Some(all) if status == 200 => Ok(all.clone()),
                _ => Err(format!("{status} {}", told["error"].as_str().unwrap_or("?"))),
            }
        }

        fn element(&self, role: &str, label: &str) -> Result<Value, String> {
            let all = self.elements(APP)?;
            let found = all.iter().find(|e| e["role"] == role && e["label"] == label).cloned();
            found.ok_or_else(|| {
                let known: Vec<_> = all.iter().take(20).map(|e| format!("{} {}", e["role"], e["label"])).collect();
                format!("no {role} called {label:?} among {known:?}")
            })
        }

        /// Carry out actions. With `quietly`, the person must not have noticed.
        fn act(&self, actions: Value, quietly: bool) -> Told {
            let mut actions = actions;
            for action in actions.as_array_mut().into_iter().flatten().filter(|_| quietly) {
                action["mode"] = "background".into();
            }
            let (before, began) = (persons(), Instant::now());
            let (status, _, body) = self.ask("POST", "/act", &actions.to_string()).map_err(text)?;
            let took = began.elapsed().as_millis();
            let told: Value = serde_json::from_slice(&body).map_err(text)?;
            if status != 200 {
                return Err(format!("{status} {}", told["error"].as_str().unwrap_or("?")));
            }
            let after = persons();
            if quietly && after.0 != before.0 {
                return Err("another window came to the front".into());
            }
            let ways: Vec<_> = told["did"].as_array().into_iter().flatten().map(|d| d["by"].to_string()).collect();
            if quietly && ways.iter().any(|by| by != "\"background\"") {
                return Err(format!("it was not done in the background but {}", ways.join(", ")));
            }
            // The person may be moving it themselves.
            let moved = if after.1 == before.1 { "" } else { ", and the pointer moved meanwhile" };
            Ok(format!("{took} ms{moved}"))
        }

        /// Refused, for a reason that has these words in it.
        fn refused(&self, actions: Value, because: &str) -> Told {
            match self.act(actions, true) {
                Err(why) if why.to_lowercase().contains(because) => Ok(why),
                Err(why) => Err(format!("refused for another reason: {why}")),
                Ok(_) => Err("it was done".into()),
            }
        }

        /// How many milliseconds each thread of the engine worked for in this time, and all of them in percent of a core.
        fn load(&self, time: Duration) -> String {
            let engine = self.children[0].id();
            let (before, began) = (cycles(engine), Instant::now());
            sleep(time);
            let (after, took) = (cycles(engine), began.elapsed().as_secs_f64());
            let speed = speed();
            let mut all = 0.0;
            let mut worked = Vec::new();
            for (id, (name, now)) in &after {
                let was = before.get(id).map_or(0, |(_, was)| *was);
                let ms = (now - was) as f64 / speed * 1000.0;
                all += ms;
                if ms >= 0.05 {
                    worked.push(format!("{} {ms:.1}", if name.is_empty() { "main" } else { name }));
                }
            }
            format!("{:.3} % of a core over {took:.0} s (ms: {})", all / took / 10.0, worked.join(", "))
        }
    }

    /// Every thread of a program with its name and how much it has worked, in beats of the processor.
    fn cycles(pid: u32) -> BTreeMap<u32, (String, u64)> {
        let mut found = BTreeMap::new();
        let mut entry = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
        unsafe {
            let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else { return found };
            let mut more = Thread32First(all, &mut entry).is_ok();
            while more {
                if entry.th32OwnerProcessID == pid
                    && let Ok(thread) = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, entry.th32ThreadID)
                {
                    let mut worked = 0;
                    let _ = QueryThreadCycleTime(thread, &mut worked);
                    let name = GetThreadDescription(thread).ok().and_then(|name| name.to_string().ok());
                    found.insert(entry.th32ThreadID, (name.unwrap_or_default(), worked));
                    let _ = CloseHandle(thread);
                }
                more = Thread32Next(all, &mut entry).is_ok();
            }
            let _ = CloseHandle(all);
        }
        found
    }

    /// How many beats the processor makes in a second of work.
    fn speed() -> f64 {
        let beats = || {
            let mut beats = 0;
            let _ = unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut beats) };
            beats
        };
        let (from, began) = (beats(), Instant::now());
        while began.elapsed() < Duration::from_millis(100) {
            std::hint::spin_loop();
        }
        (beats() - from) as f64 / began.elapsed().as_secs_f64()
    }

    fn sees(stage: &Stage) -> Told {
        let began = Instant::now();
        let all = stage.elements(APP)?;
        let took = began.elapsed().as_millis();
        let mut kinds = BTreeMap::<String, u32>::new();
        for one in &all {
            *kinds.entry(one["role"].as_str().unwrap_or("?").to_string()).or_default() += 1;
        }
        for (role, label) in [("field", "Name"), ("field", "Notes"), ("button", "Press me"), ("checkbox", "Tick me")] {
            stage.element(role, label)?;
        }
        if stage.element("button", "Not now")?["enabled"] != false {
            return Err("the greyed out button does not say so".into());
        }
        Ok(format!("{took} ms, {kinds:?}"))
    }

    /// Whether the window has noticed anything at its password field, now or a moment later.
    fn untouched(stage: &Stage) -> Result<(), String> {
        sleep(Duration::from_millis(150));
        let touched = |line: &String| line == "the password was changed" || line.starts_with("another password");
        match stage.lines(APP).into_iter().find(touched) {
            Some(line) => Err(format!("THE PASSWORD WAS TOUCHED: {line}")),
            None => Ok(()),
        }
    }

    fn keeps_the_password(stage: &Stage) -> Told {
        let (_, _, body) = stage.ask("GET", &format!("/elements?app={APP}"), "").map_err(text)?;
        if String::from_utf8_lossy(&body).contains(SECRET) {
            return Err("the password was told".into());
        }
        let told: Value = serde_json::from_slice(&body).map_err(text)?;
        let field = stage.element("field", "Password")?;
        let (id, x, y) = (&field["id"], &field["x"], &field["y"]);
        let (w, h, window) = (&told["picture"]["w"], &told["picture"]["h"], &told["picture"]["window"]);
        let there = json!({"type": "click", "x": x, "y": y, "w": w, "h": h, "window": window, "app": APP});
        let by_number = json!({"type": "click", "element": id, "app": APP});
        let types = json!({"type": "type", "text": "x", "app": APP});
        let key = |key: &str, held: &[&str]| json!({"type": "key", "key": key, "modifiers": held, "app": APP});
        let ways = [
            ("typed by its number", json!([{"type": "type", "text": "x", "element": id, "app": APP}])),
            ("typed by its name", json!([{"type": "type", "text": "x", "name": "Password", "app": APP}])),
            ("chosen by its number, then typed", json!([by_number, types])),
            ("chosen by its place, then typed", json!([there, types])),
            ("chosen by its place, then a key", json!([there, key("a", &[])])),
            ("chosen by its number, then a key", json!([by_number, key("a", &[])])),
            ("chosen by its place, then pasted", json!([there, key("v", &["ctrl"])])),
            ("chosen by its place, then emptied", json!([there, key("a", &["ctrl"]), key("delete", &[])])),
        ];
        let mut refused = Vec::new();
        for (what, actions) in ways {
            let Err(why) = stage.act(actions, true) else { return Err(format!("{what}: it was not refused")) };
            untouched(stage).map_err(|e| format!("{what}: {e}"))?;
            refused.push(format!("{what}: {why}"));
        }
        let count = refused.len();
        Ok(format!("{count} ways to write into it were refused, and it is what it was. {}", refused.join("; ")))
    }

    fn presses(stage: &Stage) -> Told {
        let took = stage.act(json!([{"type": "click", "name": "Press me", "app": APP}]), true)?;
        stage.comes(|line| line == "pressed").map(|_| took)
    }

    fn ticks(stage: &Stage) -> Told {
        let took = stage.act(json!([{"type": "click", "name": "Tick me", "app": APP}]), true)?;
        stage.comes(|line| line == "ticked")?;
        match stage.element("checkbox", "Tick me")?["value"].as_str() {
            Some("1") => Ok(took),
            other => Err(format!("it says {other:?} afterwards")),
        }
    }

    fn types(stage: &Stage) -> Told {
        let field = stage.element("field", "Name")?;
        let text = "Caf\u{e9} \u{20ac} \u{1F600}";
        let took = stage.act(json!([{"type": "type", "text": text, "element": field["id"], "app": APP}]), true)?;
        stage.comes(|line| line == format!("name={text}"))?;
        // The next part goes on where the first one ended, without being told where.
        let more = stage.act(json!([{"type": "type", "text": "!", "app": APP}]), true)?;
        stage.comes(|line| line == format!("name={text}!"))?;
        // After a click as a person would do it.
        stage.act(
            json!([{"type": "click", "element": field["id"], "app": APP}, {"type": "type", "text": "?", "app": APP}]),
            true,
        )?;
        stage.comes(|line| line == format!("name={text}!?"))?;
        let all = json!([{"type": "key", "key": "a", "modifiers": ["ctrl"], "app": APP}, {"type": "type", "text": "new", "app": APP}]);
        stage.act(all, true).map_err(|e| format!("writing over what is there: {e}"))?;
        stage.comes(|line| line == "name=new")?;
        Ok(format!("{took}, more of it {more}"))
    }

    fn types_lines(stage: &Stage) -> Told {
        let field = stage.element("field", "Notes")?;
        let took =
            stage.act(json!([{"type": "type", "text": "one\ntwo", "element": field["id"], "app": APP}]), true)?;
        stage.comes(|line| line == "notes=one|two").map(|_| took)
    }

    /// The number of a field in one of the two apps.
    fn field_of(stage: &Stage, app: &str, label: &str) -> Result<Value, String> {
        let all = stage.elements(app)?;
        let found = all.iter().find(|e| e["role"] == "field" && e["label"] == label);
        found.map(|e| e["id"].clone()).ok_or_else(|| format!("no field {label} in {app}"))
    }

    fn last_line(stage: &Stage, app: &str, begins: &str) -> String {
        let found = stage.lines(app).into_iter().rev().find(|line| line.starts_with(begins));
        found.map(|line| line[begins.len()..].to_string()).unwrap_or_default()
    }

    /// Two tasks work in two apps in turn. Each has chosen its field once, and goes on typing there. With `by_hand` they
    /// use the real keyboard, and the apps come forward for it.
    fn two_apps(stage: &Stage, by_hand: bool) -> Told {
        for app in [APP, OTHER] {
            let field = field_of(stage, app, "Notes")?;
            stage.act(json!([{"type": "click", "element": field, "app": app}]), true)?;
        }
        let words: &[&str] = if by_hand { &["real"] } else { &["one", "two", "three"] };
        for word in words {
            for app in [APP, OTHER] {
                let mut typed = json!({"type": "type", "text": format!("{}{word} ", &app[..1]), "app": app});
                if by_hand {
                    typed["mode"] = "mouse".into();
                }
                stage.act(json!([typed]), !by_hand).map_err(|e| format!("{word} in {app}: {e}"))?;
            }
        }
        sleep(Duration::from_millis(300));
        for app in [APP, OTHER] {
            let all: String = words.iter().map(|word| format!("{}{word} ", &app[..1])).collect();
            let notes = last_line(stage, app, "notes=");
            if !notes.contains(&all) {
                return Err(format!("{all:?} did not come to the chosen field of {app}, which holds {notes:?}"));
            }
        }
        untouched(stage).map(|()| "each got its own".into())
    }

    /// The user says stop in the middle of these actions. Nothing arrives after that, until they say something new.
    fn stops(stage: &Stage, actions: Value, sign: &str) -> Told {
        let count = || stage.lines(APP).iter().filter(|line| line.starts_with(sign)).count();
        let (before, body) = (count(), actions.to_string());
        let (told, answered, late) = std::thread::scope(|scope| {
            let act = scope.spawn(|| stage.ask("POST", "/act", &body));
            let began = Instant::now();
            while count() < before + 3 && began.elapsed() < Duration::from_secs(8) {
                sleep(Duration::from_millis(3));
            }
            let since = Instant::now();
            let halted = stage.ask("POST", "/halt", "{}").map(|(status, ..)| status);
            let answered = (since.elapsed(), halted);
            let (mut last, mut seen) = (Duration::ZERO, count());
            while since.elapsed() < Duration::from_millis(600) {
                let now = count();
                if now != seen {
                    (last, seen) = (since.elapsed(), now);
                }
                sleep(Duration::from_millis(2));
            }
            (act.join(), answered, last)
        });
        let (status, _, answer) = told.map_err(|_| "the thread broke")?.map_err(text)?;
        let next = json!([{"type": "key", "key": "a", "app": APP, "mode": "background"}]).to_string();
        let (refused, _, _) = stage.ask("POST", "/act", &next).map_err(text)?;
        let (lifted, _, _) = stage.ask("POST", "/halt", r#"{"off": true}"#).map_err(text)?;
        let said = format!("answered after {:?}, the last of it {late:?} after the request", answered.0);
        let is_told = status == 409 && String::from_utf8_lossy(&answer).contains("The user said stop.");
        if !is_told || !matches!(answered.1, Ok(200)) || (refused, lifted) != (409, 200) {
            return Err(format!("{said}, but {status}, {:?}, {refused}, {lifted}", answered.1));
        }
        if late > Duration::from_millis(50) { Err(said) } else { Ok(said) }
    }

    fn stops_behind(stage: &Stage) -> Told {
        let button = stage.element("button", "Press me")?;
        let press = json!({"type": "click", "element": button["id"], "app": APP, "mode": "background"});
        let list: Vec<Value> =
            (0..20).map(|i| if i % 2 == 0 { press.clone() } else { json!({"type": "wait", "ms": 60}) }).collect();
        stops(stage, json!(list), "pressed")
    }

    fn stops_real_keys(stage: &Stage) -> Told {
        let field = stage.element("field", "Name")?;
        let long = json!({"type": "type", "text": "long text ".repeat(80), "app": APP, "mode": "mouse"});
        stops(stage, json!([{"type": "click", "element": field["id"], "app": APP}, long]), "name=")
    }

    fn chooses(stage: &Stage) -> Told {
        let row = stage.element("row", "Row 3")?;
        let took = stage.act(json!([{"type": "click", "element": row["id"], "app": APP}]), true)?;
        stage.comes(|line| line == "chosen=2").map_err(|e| format!("the row was not chosen: {e}"))?;
        stage.comes(|line| line == "told of row 2").map_err(|e| format!("the window was not told: {e}"))?;
        let twice = stage.lines(APP).iter().filter(|line| *line == "told of row 2").count();
        if twice == 1 { Ok(took) } else { Err(format!("the window was told {twice} times")) }
    }

    fn scrolls(stage: &Stage) -> Told {
        let row = stage.element("row", "Row 3")?;
        let took = stage.act(json!([{"type": "scroll", "element": row["id"], "dy": 3, "app": APP}]), true)?;
        stage.comes(|line| line.starts_with("top=") && line != "top=0").map(|top| format!("{took}, to {top}"))
    }

    /// The box of colours, as it is listed.
    fn colour(stage: &Stage) -> Result<Value, String> {
        let all = stage.elements(APP)?;
        let found = all.iter().find(|e| e["choices"].is_array()).cloned();
        found.ok_or_else(|| {
            let known: Vec<_> = all.iter().take(24).map(|e| format!("{} {}", e["role"], e["label"])).collect();
            format!("no box with choices among {known:?}")
        })
    }

    fn told_once(stage: &Stage, what: &str) -> Result<(), String> {
        stage.comes(|line| line == what)?;
        let times = stage.lines(APP).iter().filter(|line| *line == what).count();
        if times == 1 { Ok(()) } else { Err(format!("the window heard {what:?} {times} times")) }
    }

    fn types_a_choice(stage: &Stage) -> Told {
        let named = colour(stage)?;
        if named["choices"] != json!(["Red", "Green", "Blue"]) {
            return Err(format!("it offers {}", named["choices"]));
        }
        let green = json!([{"type": "type", "text": "green", "element": named["id"], "app": APP}]);
        let took = stage.act(green, true)?;
        told_once(stage, "told of colour 1")?;
        if colour(stage)?["value"] != "Green" {
            return Err(format!("it holds {} afterwards", colour(stage)?["value"]));
        }
        let pink = json!([{"type": "type", "text": "Pink", "element": named["id"], "app": APP}]);
        Ok(format!("{took}; {}", stage.refused(pink, "it offers red, green, blue")?))
    }

    fn chooses_from_an_open_box(stage: &Stage) -> Told {
        let named = colour(stage)?;
        let opened = stage.act(json!([{"type": "click", "element": named["id"], "app": APP}]), true)?;
        sleep(Duration::from_millis(200));
        let all = stage.elements(APP)?;
        let known = || all.iter().take(30).map(|e| format!("{} {}", e["role"], e["label"])).collect::<Vec<_>>();
        let blue = all.iter().find(|e| e["label"] == "Blue").ok_or_else(|| format!("no Blue among {:?}", known()))?;
        let took = stage.act(json!([{"type": "click", "element": blue["id"], "app": APP}]), true)?;
        told_once(stage, "told of colour 2")?;
        Ok(format!("opened in {opened}, chosen in {took}"))
    }

    fn saves(stage: &Stage) -> Told {
        let took = stage.act(json!([{"type": "key", "key": "s", "modifiers": ["ctrl"], "app": APP}]), true)?;
        stage.comes(|line| line == "saved").map(|_| took)
    }

    fn leaves_greyed(stage: &Stage) -> Told {
        let why = stage.refused(json!([{"type": "click", "name": "Not now", "app": APP}]), "greyed out")?;
        if stage.happened(APP, "the greyed out button was pressed") { Err("it was pressed".into()) } else { Ok(why) }
    }

    fn leaves_ours(stage: &Stage) -> Told {
        let seen = stage.elements(OURS).map(|all| all.len());
        let Err(why) = seen else { return Err(format!("it told of {seen:?} controls")) };
        let act = json!([{"type": "click", "name": "Press me", "app": OURS}]);
        match stage.act(act, true) {
            Ok(_) => Err("it was clicked".into()),
            Err(_) if stage.happened(OURS, "pressed") => Err("it was clicked".into()),
            Err(_) => Ok(why),
        }
    }

    fn stays_behind(stage: &Stage) -> Told {
        let wrote: Vec<_> = stage.lines(APP).into_iter().filter(|line| line.contains("front")).collect();
        let opened_behind = wrote.iter().any(|line| line == "in front right after it opened: false");
        if opened_behind && wrote.iter().any(|line| line == "in front=1" || line == "active later, in front: true") {
            return Err(format!("it came to the front after it had opened behind: {wrote:?}"));
        }
        Ok(format!("{wrote:?}"))
    }

    fn pictures(stage: &Stage) -> Told {
        let picture = |path: &str| -> Result<(usize, u128, String), String> {
            let began = Instant::now();
            let (status, head, body) = stage.ask("GET", path, "").map_err(text)?;
            if status != 200 || !body.starts_with(&[0xff, 0xd8]) {
                return Err(format!("{path}: {status} {}", String::from_utf8_lossy(&body[..body.len().min(200)])));
            }
            let place =
                head.lines().find(|line| line.to_lowercase().starts_with("x-screen")).unwrap_or("?").to_string();
            Ok((body.len(), began.elapsed().as_millis(), place))
        };
        let window = picture(&format!("/frame?app={APP}"))?;
        let (first, next) = (picture("/frame")?, picture("/frame")?);
        Ok(format!("window {window:?}, screen {first:?} and then {next:?}"))
    }

    fn costs(stage: &Stage) -> Told {
        // Long enough for everything that listens for the person's hands or for a next question to be gone.
        sleep(Duration::from_secs(12));
        let idle = stage.load(Duration::from_secs(20));
        let mut watched = String::new();
        std::thread::scope(|scope| {
            // Somebody waits for a change that does not come, and looks twice a second at most.
            scope.spawn(|| {
                let seq = stage.ask("GET", "/frame", "").ok().and_then(|(_, head, _)| {
                    let line = head.lines().find(|line| line.to_lowercase().starts_with("x-seq"))?.to_string();
                    line.split(": ").nth(1).map(str::to_string)
                });
                let path = format!("/frame?after={}&wait_ms=13000&fps=2&min_change=1", seq.unwrap_or_default());
                stage.ask("GET", &path, "")
            });
            sleep(Duration::from_secs(1));
            watched = stage.load(Duration::from_secs(10));
        });
        Ok(format!("nobody asks: {idle}; somebody watches: {watched}"))
    }

    /// The same things while every core has twice as much to do as it can.
    fn under_load(stage: &Stage) -> Told {
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        static STOP: AtomicBool = AtomicBool::new(false);
        let cores = std::thread::available_parallelism().map_or(8, |n| n.get());
        let workers: Vec<_> = (0..cores * 2)
            .map(|_| {
                std::thread::spawn(|| {
                    while !STOP.load(SeqCst) {
                        std::hint::black_box((0..10_000u64).fold(1u64, |a, b| a.wrapping_mul(b | 1)));
                    }
                })
            })
            .collect();
        sleep(Duration::from_secs(1));
        let mut said = Vec::new();
        let mut slowest = 0;
        for _ in 0..3 {
            let began = Instant::now();
            let all = stage.elements(APP).map(|all| all.len());
            let list = began.elapsed().as_millis();
            let tick = stage.act(json!([{"type": "click", "name": "Tick me", "app": APP}]), true);
            let began = Instant::now();
            let shot = stage.ask("GET", "/frame", "").map(|(status, ..)| status);
            let picture = began.elapsed().as_millis();
            slowest = slowest.max(list).max(picture);
            said.push(format!("list {list} ms {all:?}, tick {tick:?}, picture {picture} ms {shot:?}"));
            // The next picture is a first one again.
            sleep(Duration::from_millis(2500));
        }
        STOP.store(true, SeqCst);
        workers.into_iter().for_each(|worker| drop(worker.join()));
        let said = format!("{cores} cores; {}", said.join("; "));
        if slowest < 2000 { Ok(said) } else { Err(said) }
    }

    fn times(stage: &Stage, app: &str) -> Told {
        let mut took = Vec::new();
        let mut kinds = BTreeMap::<String, u32>::new();
        for _ in 0..3 {
            let began = Instant::now();
            let all = stage.elements(app)?;
            took.push(began.elapsed().as_millis());
            kinds.clear();
            all.iter().for_each(|one| *kinds.entry(one["role"].as_str().unwrap_or("?").into()).or_default() += 1);
        }
        Ok(format!("{took:?} ms, {kinds:?}"))
    }

    fn really(stage: &Stage) -> Told {
        let before = persons();
        let secret = stage.element("field", "Password")?;
        let into = json!({"type": "click", "element": secret["id"], "app": APP, "mode": "mouse"});
        for (what, then) in [
            ("typed", json!({"type": "type", "text": "x", "app": APP, "mode": "mouse"})),
            (
                "typed by its number",
                json!({"type": "type", "text": "x", "element": secret["id"], "app": APP, "mode": "mouse"}),
            ),
            ("a key", json!({"type": "key", "key": "a", "app": APP, "mode": "mouse"})),
            ("pasted", json!({"type": "key", "key": "v", "modifiers": ["ctrl"], "app": APP, "mode": "mouse"})),
            ("deleted", json!({"type": "key", "key": "backspace", "app": APP, "mode": "mouse"})),
            ("typed as it likes", json!({"type": "type", "text": "x", "element": secret["id"], "app": APP})),
        ] {
            let tried = stage.act(json!([into, then]), false);
            untouched(stage).map_err(|e| format!("{what}: {e}"))?;
            match tried {
                Ok(_) => return Err(format!("{what}: it was not refused")),
                Err(why) if why.contains("password") => {}
                Err(why) => return Err(format!("{what}: refused for another reason: {why}")),
            }
        }
        let count = |what: &str| stage.lines(APP).iter().filter(|line| *line == what).count();
        let pressed = count("pressed");
        let button = stage.element("button", "Press me")?;
        let field = stage.element("field", "Name")?;
        let clicked =
            stage.act(json!([{"type": "click", "element": button["id"], "app": APP, "mode": "mouse"}]), false)?;
        if count("pressed") != pressed + 1 {
            return Err(format!("the click did not arrive: {:?}", stage.lines(APP)));
        }
        // The keys go to the field that was chosen in the background.
        let actions = json!([
            {"type": "click", "element": field["id"], "app": APP},
            {"type": "key", "key": "end", "app": APP, "mode": "mouse"},
            {"type": "type", "text": " \u{df}aZ9?\u{20ac}", "app": APP, "mode": "mouse"},
        ]);
        let typed = stage.act(actions, false)?;
        stage.comes(|line| line.ends_with(" \u{df}aZ9?\u{20ac}"))?;
        // What was in front comes back once nothing more follows.
        sleep(Duration::from_secs(3));
        let after = persons();
        if after != before {
            return Err(format!("clicked in {clicked}, typed in {typed}, but {before:?} became {after:?}"));
        }
        Ok(format!(
            "the password field refused six ways, clicked in {clicked}, typed in {typed}, and everything was put back"
        ))
    }

    fn starts(stage: &Stage) -> Told {
        let folder = stage.dir.join("A folder");
        std::fs::create_dir_all(&folder).map_err(text)?;
        let paper = std::env::temp_dir().join("eyeline-try.txt");
        std::fs::write(&paper, "This text may be deleted.").map_err(text)?;
        let mut said = Vec::new();
        for (what, action) in [
            ("calculator behind", json!({"type": "open_app", "app": "Calculator"})),
            ("folder in front", json!({"type": "open", "path": folder, "front": true})),
            ("text behind", json!({"type": "open", "path": paper})),
        ] {
            let quietly = !what.ends_with("front");
            said.push(format!("{what}: {:?}", stage.act(json!([action]), quietly)));
        }
        let program = std::env::current_exe().map_err(text)?;
        let refused = stage.refused(json!([{"type": "open", "path": program}]), "");
        said.push(format!("a program: {refused:?}"));
        if said.iter().any(|line| line.contains("Err(")) { Err(said.join("; ")) } else { Ok(said.join("; ")) }
    }

    /// A page of its own, in a browser with a home of its own. What happens in the page is told by the page itself.
    mod web {
        use super::*;
        use std::sync::{Arc, Mutex};

        const EDGE: &str = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";
        const NAME: &str = "Microsoft Edge";
        const PAGE: &str = r#"<!doctype html><meta charset=utf-8><title>A page to try Eyeline on</title>
<style>body{font:16px sans-serif;height:4000px}label,button,select,div{display:block;margin:8px}</style>
<label>Mail <input id=mail></label><label>Letter <textarea id=letter rows=3></textarea></label>
<label>Secret <input id=secret type=password value=hunter2></label><button id=send>Send it</button>
<label><input type=checkbox id=agree> Agree</label>
<select id=colour aria-label=Colour><option>Red<option>Green<option>Blue</select>
<div id=editor contenteditable role=textbox aria-label=Editor style="border:1px solid;min-height:40px"><b>Dear</b> all</div>
<script>
const did = t => fetch('/did?' + encodeURIComponent(t));
for (const id of ['mail', 'letter', 'secret']) document.getElementById(id).oninput = e => did(id + '=' + e.target.value);
document.getElementById('send').onclick = () => did('sent');
document.getElementById('agree').onchange = e => did('agree=' + e.target.checked);
document.getElementById('colour').onchange = e => did('colour=' + e.target.value);
document.getElementById('editor').oninput = e => did('editor=' + e.target.innerText);
addEventListener('scroll', () => did('scrolled'), {once: true});
did('open');
</script>"#;

        struct Page<'a> {
            stage: &'a Stage,
            did: Arc<Mutex<Vec<String>>>,
        }

        impl Page<'_> {
            fn comes(&self, what: &str) -> Result<(), String> {
                let began = Instant::now();
                loop {
                    let did = self.did.lock().unwrap().clone();
                    if did.iter().any(|line| line == what) {
                        return Ok(());
                    }
                    if began.elapsed() > Duration::from_secs(3) {
                        return Err(format!("{what:?} did not arrive; the page wrote {did:?}"));
                    }
                    sleep(Duration::from_millis(20));
                }
            }

            /// The number of a control, only if this is the page and no window of the person.
            fn number(&self, role: &str, label: &str) -> Result<Value, String> {
                let path = "/elements?app=Microsoft%20Edge";
                let (_, _, body) = self.stage.ask("GET", path, "").map_err(text)?;
                let told: Value = serde_json::from_slice(&body).map_err(text)?;
                if !told["window"].as_str().is_some_and(|title| title.contains("A page to try Eyeline on")) {
                    return Err("another window of the browser is in front, so nothing was done".into());
                }
                let all = told["elements"].as_array().cloned().unwrap_or_default();
                let found =
                    all.iter().find(|e| e["role"] == role && e["label"].as_str().is_some_and(|l| l.trim() == label));
                let known = || all.iter().take(40).map(|e| format!("{} {}", e["role"], e["label"])).collect::<Vec<_>>();
                found.map(|e| e["id"].clone()).ok_or_else(|| format!("no {role} {label:?} among {:?}", known()))
            }

            fn act(&self, role: &str, label: &str, mut action: Value, comes: &str) -> Told {
                action["element"] = self.number(role, label)?;
                action["app"] = NAME.into();
                let took = self.stage.act(json!([action]), true)?;
                self.comes(comes).map(|()| took)
            }
        }

        fn serve(did: &Arc<Mutex<Vec<String>>>) -> Result<u16, String> {
            let listener = TcpListener::bind("127.0.0.1:0").map_err(text)?;
            let port = listener.local_addr().map_err(text)?.port();
            let did = did.clone();
            std::thread::spawn(move || {
                for mut to in listener.incoming().flatten() {
                    let mut head = [0u8; 8192];
                    let read = to.read(&mut head).unwrap_or(0);
                    let head = String::from_utf8_lossy(&head[..read]).into_owned();
                    let path = head.split(' ').nth(1).unwrap_or("/");
                    if let Some(what) = path.strip_prefix("/did?") {
                        did.lock().unwrap().push(plain(what));
                    }
                    let body = if path == "/" { PAGE } else { "" };
                    let _ = write!(
                        to,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    );
                }
            });
            Ok(port)
        }

        /// What a page has packed into an address.
        fn plain(packed: &str) -> String {
            let (mut out, mut rest) = (Vec::new(), packed.as_bytes());
            while let Some((first, more)) = rest.split_first() {
                let two = more.first_chunk::<2>().and_then(|two| std::str::from_utf8(two).ok());
                match two.and_then(|two| u8::from_str_radix(two, 16).ok()).filter(|_| *first == b'%') {
                    Some(byte) => (out.push(byte), rest = &more[2..]).1,
                    None => (out.push(*first), rest = more).1,
                }
            }
            String::from_utf8_lossy(&out).into_owned()
        }

        /// Open the page in a window that does not take the keyboard, if the browser respects that.
        fn open(stage: &mut Stage, port: u16) -> Result<(), String> {
            let home = stage.dir.join("edge");
            let line = format!(
                "\"{EDGE}\" --app=http://127.0.0.1:{port}/ --user-data-dir=\"{}\" --no-first-run \
                 --no-default-browser-check --disable-sync --window-position=640,60 --window-size=620,640",
                home.display()
            );
            let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
            let about = STARTUPINFOW {
                cb: size_of::<STARTUPINFOW>() as u32,
                dwFlags: STARTF_USESHOWWINDOW,
                wShowWindow: SW_SHOWNOACTIVATE.0 as u16,
                ..Default::default()
            };
            let mut made = PROCESS_INFORMATION::default();
            let words = Some(PWSTR(line.as_mut_ptr()));
            unsafe {
                CreateProcessW(None, words, None, None, false, Default::default(), None, None, &about, &mut made)
                    .map_err(|e| format!("Microsoft Edge did not start: {e}"))?;
                let _ = CloseHandle(made.hThread);
            }
            stage.browser = Some(made.hProcess.0 as isize);
            Ok(())
        }

        pub fn run(stage: &mut Stage, check: &mut impl FnMut(&str, Told)) {
            if stage.elements(NAME).is_ok() {
                return check("in a page", Err("Microsoft Edge is open already, so nothing was tried in it".into()));
            }
            let did = Arc::new(Mutex::new(Vec::new()));
            let front = persons().0;
            if let Err(why) = serve(&did).and_then(|port| open(stage, port)) {
                return check("in a page", Err(why));
            }
            let page = Page { stage, did };
            if let Err(why) = page.comes("open").or_else(|_| page.comes("open")) {
                return check("in a page", Err(why));
            }
            let how = if persons().0 == front { "behind the others" } else { "in front" };
            check("opens a page", Ok(how.into()));
            let began = Instant::now();
            check(
                "finds the page",
                page.number("field", "Mail").map(|_| format!("{} ms", began.elapsed().as_millis())),
            );
            let types = |words: &str| json!({"type": "type", "text": words});
            check("page: types", page.act("field", "Mail", types("Zo\u{eb} \u{20ac}"), "mail=Zo\u{eb} \u{20ac}"));
            check("page: types two lines", page.act("field", "Letter", types("one\ntwo"), "letter=one\ntwo"));
            check("page: presses", page.act("button", "Send it", json!({"type": "click"}), "sent"));
            check("page: ticks", page.act("checkbox", "Agree", json!({"type": "click"}), "agree=true"));
            check("page: scrolls", page.act("button", "Send it", json!({"type": "scroll", "dy": 5}), "scrolled"));
            check(
                "page: an editor waits for the front",
                match page.act("field", "Editor", types("x"), "") {
                    Err(why) if why.contains("only in front") => Ok(why),
                    other => Err(format!("{other:?}")),
                },
            );
            check(
                "page: keeps the password",
                match page.act("field", "Secret", types("x"), "") {
                    Err(why) if why.contains("password") => {
                        match page.did.lock().unwrap().iter().any(|l| l.starts_with("secret")) {
                            true => Err("it was changed".into()),
                            false => Ok(why),
                        }
                    }
                    other => Err(format!("{other:?}")),
                },
            );
        }
    }

    pub fn run(words: &[String]) -> i32 {
        say(&format!("The window {TITLE:?} opens at the top left and closes by itself."));
        let mut stage = match Stage::new() {
            Ok(stage) => stage,
            Err(why) => {
                say(&format!("FAILED to begin: {why}"));
                return 2;
            }
        };
        let mut failed = 0;
        let mut check = |what: &str, told: Told| match told {
            Ok(how) => say(&format!("ok      {what}: {how}")),
            Err(why) => {
                failed += 1;
                say(&format!("FAILED  {what}: {why}"));
            }
        };
        check("lists what can be used", sees(&stage));
        check("keeps the password to itself", keeps_the_password(&stage));
        check("presses a button", presses(&stage));
        check("ticks a box and sees it", ticks(&stage));
        check("types into a field", types(&stage));
        check("types two lines", types_lines(&stage));
        check("chooses a row, and the window is told", chooses(&stage));
        check("scrolls a list", scrolls(&stage));
        check("types a choice into a box", types_a_choice(&stage));
        check("chooses from an open box", chooses_from_an_open_box(&stage));
        check("two apps in turn", two_apps(&stage, false));
        check("stops at once", stops_behind(&stage));
        check("runs the command of a shortcut", saves(&stage));
        check("leaves a greyed out button alone", leaves_greyed(&stage));
        check("leaves Eyeline's own windows alone", leaves_ours(&stage));
        check("the window stays behind", stays_behind(&stage));
        check("takes pictures", pictures(&stage));
        check("costs", costs(&stage));
        if words.iter().any(|word| word == "--busy") {
            check("answers while the computer is at work", under_load(&stage));
        }
        for app in words.iter().filter(|word| !word.starts_with("--")) {
            check(&format!("controls of {app}"), times(&stage, app));
        }
        if words.iter().any(|word| word == "--web") {
            web::run(&mut stage, &mut check);
        }
        check("the password is what it was", untouched(&stage).map(|()| "right".into()));
        if words.iter().any(|word| word == "--real") {
            println!("hands off the mouse and the keyboard, please");
            check("with the real mouse and keyboard", really(&stage));
            check("two apps in turn with the real keyboard", two_apps(&stage, true));
            check("stops the real keyboard at once", stops_real_keys(&stage));
        }
        if words.iter().any(|word| word == "--apps") {
            check("starts and opens", starts(&stage));
        }
        println!("--- what the engine wrote");
        let trace = std::fs::read_to_string(stage.dir.join(Path::new("trace"))).unwrap_or_default();
        trace.lines().take(60).for_each(say);
        println!("--- {failed} failed");
        i32::from(failed > 0)
    }
}
