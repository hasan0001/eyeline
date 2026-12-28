//! eyeline: capture the desktop, keep only the newest frame, serve it to AI clients.

mod apps;
mod bar;
#[cfg(unix)]
mod big_alloc;
#[cfg(target_os = "linux")]
mod bus;
mod capture;
#[cfg(any(target_os = "linux", test))]
mod cast;
mod changes;
mod control;
#[cfg(any(windows, test))]
mod duplication;
mod encode;
mod files;
mod governor;
mod hand;
mod hub;
mod input;
mod launch;
mod live;
mod mcp;
#[cfg(all(windows, test))]
mod on_windows;
mod orders;
mod presets;
#[cfg_attr(not(feature = "input"), allow(dead_code))]
mod quiet;
mod rank;
mod scene;
#[cfg(target_os = "macos")]
mod sck;
mod server;
mod settings;
#[cfg(unix)]
mod shm;
mod token;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(test, allow(dead_code))]
mod x11;

use control::Control;
use encode::Encoder;
use hub::Hub;
use input::Input;
use live::Live;
use settings::Store;
use std::io;
use std::net::{IpAddr, TcpListener};
use std::process::exit;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

/// Frame-sized buffers come straight from mmap, so freeing one returns its pages
/// at once. macOS malloc keeps freed large blocks resident, which would hold idle
/// RSS at the size of the biggest capture.
#[cfg(unix)]
#[global_allocator]
static ALLOC: big_alloc::BigAlloc = big_alloc::BigAlloc;

const USAGE: &str = "\
eyeline: your screen, live, for any AI on this computer

  eyeline mcp       let an AI app such as Claude Code or Codex see and use the screen; the AI app starts
                    this itself, and it starts eyeline when it is not running

  --window          open eyeline's window in your browser, and start eyeline if it is not running;
                    double-clicking the macOS app does the same
  --bar             open eyeline's floating bar, where you talk to an AI that sees your screen (macOS)
  --background      start without opening anything, for programs that start eyeline themselves
  --port N          listen port (7878)
  --bind ADDR       listen address (127.0.0.1)
  --monitor N       monitor index (0)
  --max-edge N      longest side of a frame kept, in pixels (1280)
  --live-fps N      most pictures per second in the live video (30)
  --live-edge N     longest side of the live video, in pixels (1920)
  --live-mbps N     live video bit rate, in megabits per second (6)
  --cpu-budget P    CPU the process may use, percent of one core (5.0)
  --token TOKEN     the bearer token that clients have to send; without this option it is the one in
                    ~/.eyeline/token, which eyeline makes at its first start and only you can read
  --allow-input     let clients move the mouse and type in this run; the switch in eyeline's window
                    does it for good
  --shm NAME        also write the newest frame to POSIX shared memory (unix)
";

struct Config {
    window: bool,
    bar: bool,
    background: bool,
    port: u16,
    bind: String,
    monitor: usize,
    max_edge: u32,
    cpu_budget: f32,
    live: live::Config,
    token: Option<String>,
    allow_input: bool,
    shm: Option<String>,
}

pub struct App {
    pub hub: Arc<Hub>,
    pub encoder: Arc<Encoder>,
    pub live: Arc<Live>,
    pub input: Input,
    pub orders: orders::Orders,
    pub control: Control,
    pub settings: Arc<Store>,
    pub token: String,
    pub budget: f32,
    pub camera: capture::Camera,
    /// Clients being served now.
    pub clients: AtomicUsize,
}

fn parse_args(args: &[String]) -> Result<Config, String> {
    let mut cfg = Config {
        window: false,
        bar: false,
        background: false,
        port: 7878,
        bind: "127.0.0.1".into(),
        monitor: 0,
        max_edge: 1280,
        cpu_budget: 5.0,
        live: live::Config { monitor: 0, fps: 30, max_edge: 1920, bits_per_second: 6_000_000 },
        token: None,
        allow_input: false,
        shm: None,
    };
    let mut args = args.iter().cloned();
    while let Some(arg) = args.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) => (f.to_string(), Some(v.to_string())),
            None => (arg, None),
        };
        let mut value = |name: &str| inline.clone().or_else(|| args.next()).ok_or(format!("{name} needs a value"));
        fn number<T: std::str::FromStr>(flag: &str, v: String) -> Result<T, String> {
            v.parse().map_err(|_| format!("{flag}: {v:?} is not a valid number"))
        }
        match flag.as_str() {
            "--port" => cfg.port = number(&flag, value(&flag)?)?,
            "--bind" => cfg.bind = value(&flag)?,
            "--monitor" => cfg.monitor = number(&flag, value(&flag)?)?,
            "--max-edge" => cfg.max_edge = number::<u32>(&flag, value(&flag)?)?.clamp(64, 8192),
            "--live-fps" => cfg.live.fps = number::<u32>(&flag, value(&flag)?)?.clamp(1, 60),
            "--live-edge" => cfg.live.max_edge = number::<u32>(&flag, value(&flag)?)?.clamp(320, 3840),
            "--live-mbps" => {
                cfg.live.bits_per_second = (number::<f32>(&flag, value(&flag)?)?.clamp(0.2, 50.0) * 1e6) as u32
            }
            "--cpu-budget" => cfg.cpu_budget = number::<f32>(&flag, value(&flag)?)?.max(0.1),
            "--token" => cfg.token = Some(value(&flag)?),
            "--shm" => cfg.shm = Some(value(&flag)?),
            "--allow-input" => cfg.allow_input = true,
            "--window" => cfg.window = true,
            "--bar" => cfg.bar = true,
            "--background" => cfg.background = true,
            "--help" | "-h" => {
                print!("{USAGE}");
                exit(0);
            }
            other => return Err(format!("unknown flag {other}")),
        }
    }
    cfg.live.monitor = cfg.monitor;
    Ok(cfg)
}

/// Run at lower priority so heavy apps always win the CPU. Elsewhere each thread does that for itself (see `rank`).
#[cfg(target_os = "macos")]
fn lower_priority() {
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
}

/// The token of an engine that was started without one. Says where it is, never what it is.
fn own_token() -> String {
    let kept = token::state_file("token").and_then(|path| Ok((token::kept_token(&path)?, path)));
    match kept {
        Ok((token, path)) => {
            eprintln!("eyeline: clients need the token in {}", path.display());
            token
        }
        Err(e) => {
            eprintln!("eyeline: cannot keep a token in ~/.eyeline ({e}); pass --token instead");
            exit(1);
        }
    }
}

/// Keep Ctrl+C, `kill` and a closed terminal from ending the program between a press and its release. Threads
/// started after this keep them out too, so that only `end_when_told` hears them.
#[cfg(unix)]
fn hold_stop_signals() -> libc::sigset_t {
    unsafe {
        let mut stop = std::mem::zeroed();
        libc::sigemptyset(&mut stop);
        libc::sigaddset(&mut stop, libc::SIGINT);
        libc::sigaddset(&mut stop, libc::SIGTERM);
        // Under `nohup` this signal is ignored, and has to stay so.
        let mut now: libc::sigaction = std::mem::zeroed();
        libc::sigaction(libc::SIGHUP, std::ptr::null(), &mut now);
        if now.sa_sigaction != libc::SIG_IGN {
            libc::sigaddset(&mut stop, libc::SIGHUP);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &stop, std::ptr::null_mut());
        stop
    }
}

#[cfg(unix)]
fn end_when_told(app: Arc<App>, stop: libc::sigset_t) {
    let wait = move || {
        let mut signal = 0;
        while unsafe { libc::sigwait(&stop, &mut signal) } != 0 {}
        end(&app)
    };
    std::thread::Builder::new().name("stop".into()).spawn(wait).expect("spawn the thread that waits for Ctrl+C");
}

/// End with the X server. Its connection to that one stays, so after the next log in it would be there and see nothing.
#[cfg(target_os = "linux")]
fn end_with_the_desktop(app: Arc<App>) {
    let Ok(desktop) = x11::open() else { return };
    let wait = move || {
        desktop.wait_until_gone();
        end(&app)
    };
    std::thread::Builder::new()
        .name("desktop".into())
        .spawn(wait)
        .expect("spawn the thread that waits for the log out");
}

/// End as it should be when somebody presses Ctrl+C, closes the terminal, signs out or turns the computer off.
#[cfg(windows)]
fn end_when_told(app: Arc<App>) {
    use windows::Win32::System::Console::SetConsoleCtrlHandler;
    static APP: std::sync::OnceLock<Arc<App>> = std::sync::OnceLock::new();
    unsafe extern "system" fn told(_why: u32) -> windows::core::BOOL {
        // Windows calls this on a thread of its own.
        APP.get().is_some_and(|app| end(app)).into()
    }
    if APP.set(app).is_ok()
        && let Err(e) = unsafe { SetConsoleCtrlHandler(Some(told), true) }
    {
        trace(|| format!("Windows does not tell when to end ({e})"));
    }
}

/// Have Windows give every place in the real pixels of its display, as the picture has them.
#[cfg(windows)]
fn prepare() {
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// End the program with nothing left behind: no key held, no shared memory.
pub fn end(app: &App) -> ! {
    app.input.end();
    #[cfg(unix)]
    shm::unlink();
    exit(0)
}

/// A new key for the owner's window, readable only by this user. Without the file the window cannot
/// be opened, but clients can still be served.
fn control_key(host: &str) -> io::Result<String> {
    let key = token::random_token()?;
    let saved = control::key_file(host).and_then(|path| token::write_private_file(&path, &key));
    if let Err(e) = saved {
        eprintln!("eyeline: cannot save the key of the eyeline window in ~/.eyeline ({e}), so it will not open");
    }
    Ok(key)
}

/// Something that only the live check wants to know (scripts/live/check.py), which sets EYELINE_TRACE.
fn trace(say: impl FnOnce() -> String) {
    if std::env::var_os("EYELINE_TRACE").is_some() {
        eprintln!("trace: {}", say());
    }
}

fn main() {
    #[cfg(windows)]
    prepare();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["mcp"] {
        mcp::run();
    }
    let cfg = parse_args(&args).unwrap_or_else(|e| {
        eprintln!("eyeline: {e}\n\n{USAGE}");
        exit(2);
    });
    if cfg.bar {
        exit(bar::open(None).map_or_else(
            |e| {
                eprintln!("eyeline: {e}");
                1
            },
            |()| 0,
        ));
    }
    let host = control::page_host(&cfg.bind, cfg.port);
    // Whoever double-clicks the app wants the eye. Its page is there for those who have no eye, or ask for it.
    let is_double_click = args.is_empty() && launch::in_app_bundle();
    if is_double_click && bar::find().is_some() {
        match bar::open(None) {
            Ok(()) => exit(0),
            Err(why) => eprintln!("eyeline: {why}"),
        }
    }
    if cfg.window || is_double_click {
        // The page is served to this computer only, so the engine has to listen here.
        if !cfg.bind.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified()) {
            eprintln!("eyeline: --window needs an engine on this computer, so leave --bind at 127.0.0.1");
            exit(2);
        }
        launch::open_window(&host, &args);
    }
    // Before the port is open, so that whoever is answered can also read the token.
    let token = cfg.token.unwrap_or_else(own_token);
    // Before anything is written, so a second start never replaces the running one's token or key.
    let listener = TcpListener::bind((cfg.bind.as_str(), cfg.port)).unwrap_or_else(|e| {
        if e.kind() == io::ErrorKind::AddrInUse {
            launch::hand_over(&host, !cfg.background);
        }
        eprintln!("eyeline: cannot listen on {}:{}: {e}", cfg.bind, cfg.port);
        exit(1);
    });
    #[cfg(unix)]
    let stop = hold_stop_signals();
    #[cfg(target_os = "macos")]
    lower_priority();
    let settings = Store::open_default().unwrap_or_else(|e| {
        eprintln!("eyeline: cannot read ~/.eyeline/settings.json ({e}); fix or delete it, then start again");
        exit(1);
    });
    let input = Input::start(cfg.allow_input, settings.clone()).unwrap_or_else(|e| {
        eprintln!("eyeline: {e}");
        exit(1);
    });

    let hub = Hub::new();
    let encoder = Arc::new(Encoder::new());
    #[cfg(unix)]
    let shm = cfg.shm.as_deref().map(|name| {
        shm::Shm::create(name, cfg.max_edge).unwrap_or_else(|e| {
            eprintln!("eyeline: --shm {name}: {e}");
            exit(1);
        })
    });
    #[cfg(not(unix))]
    if cfg.shm.is_some() {
        eprintln!("eyeline: --shm needs a unix system");
        exit(2);
    }
    capture::spawn(
        hub.clone(),
        encoder.clone(),
        capture::Settings {
            monitor: cfg.monitor,
            max_edge: cfg.max_edge,
            owner: settings.clone(),
            #[cfg(unix)]
            shm,
        },
    );
    governor::spawn(hub.clone(), cfg.cpu_budget);

    let live = Live::spawn(cfg.live, settings.clone());
    let key = control_key(&host).unwrap_or_else(|e| {
        eprintln!("eyeline: cannot make a key for the eyeline window: {e}");
        exit(1);
    });
    eprintln!("eyeline: listening on http://{}:{}", cfg.bind, cfg.port);
    let app = Arc::new(App {
        hub,
        encoder,
        live,
        input,
        orders: orders::Orders::open(token::state_file("routines.json").ok()),
        control: Control::new(key, host),
        settings,
        token,
        budget: cfg.cpu_budget,
        camera: capture::Camera { monitor: cfg.monitor, max_edge: cfg.max_edge },
        clients: AtomicUsize::new(0),
    });
    #[cfg(unix)]
    end_when_told(app.clone(), stop);
    #[cfg(target_os = "linux")]
    if !x11::is_wayland() {
        end_with_the_desktop(app.clone());
    }
    #[cfg(windows)]
    end_when_told(app.clone());
    #[cfg(target_os = "macos")]
    {
        let served = app.clone();
        let serve = move || server::serve(served, listener);
        std::thread::Builder::new().name("server".into()).spawn(serve).expect("spawn the thread that serves");
        apps::take_events(move || end(&app))
    }
    #[cfg(not(target_os = "macos"))]
    server::serve(app, listener);
}

#[cfg(test)]
impl App {
    /// An engine that cannot capture the screen: a test publishes the pictures itself.
    fn for_test(settings_file: std::path::PathBuf, host: &str) -> App {
        let settings = Store::open(settings_file).unwrap();
        App {
            hub: Hub::new(),
            encoder: Arc::new(Encoder::new()),
            live: Live::idle(),
            input: Input::start(false, settings.clone()).ok().unwrap(),
            orders: orders::Orders::default(),
            control: Control::new("the-control-key".into(), host.into()),
            settings,
            token: "client-token".into(),
            budget: 5.0,
            camera: capture::Camera { monitor: 0, max_edge: 1280 },
            clients: AtomicUsize::new(0),
        }
    }
}
