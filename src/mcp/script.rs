//! Runs the small scripts in which an AI works something out, or goes through a list by itself. In its head it would think about
//! a puzzle for half a minute, and with one call for each step it would look and think again after every one.
//!
//! A script sees only what the AI has written into it, and what stands in the windows that it asks for. It has no files, no
//! network and nothing else of this computer, so nobody has to be asked before it runs.

use super::meant;
use boa_engine::builtins::promise::PromiseState;
use boa_engine::error::RuntimeLimitError;
use boa_engine::object::builtins::JsPromise;
use boa_engine::{
    Context, JsArgs, JsError, JsNativeError, JsResult, JsString, JsValue, NativeFunction, Script, Source,
};
use serde_json::Value;
use std::cell::RefCell;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::task::{self, Poll, Waker};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Whoever thinks for longer without a step has written a script that finds no end.
/// The hardest of the puzzles that people solve by hand take a simple search 4 s here, and one that was made against such a search
/// 18 s. What was read wrong has no solution, and to find that out takes longest of all.
const THINKS: Duration = Duration::from_secs(15);
const NO_END: &str = "it found no end within 15 seconds. Check first that what you have read there adds up, then try the places \
                      with the fewest choices first";
const LOOPS: u64 = 50_000_000;
/// After so many of its small steps it is asked whether anybody still waits for it, some hundred times in a second.
const TURN: u32 = 1_000_000;
const DEEP: usize = 4000;
const LEFT_ALONE: &str = "nobody waits for it any more";
const STACK: usize = 64 << 20;
/// In letters: the most that goes back to the AI of what a script prints.
const SAID: usize = 12_000;
/// For so many seconds it looks on if it does not say how long.
const WATCHES: f64 = 5.0;

/// What a script can do besides thinking.
pub trait World {
    /// Take these steps now.
    fn act(&mut self, steps: Vec<Value>) -> Result<(), No>;
    /// What stands in the window of this app, or in the one in front, once it has come to rest.
    fn read(&mut self, app: Option<&str>) -> Result<Value, No>;
    /// Take these steps, look on for so many seconds, and tell what has changed.
    fn watch(&mut self, seconds: f64, app: Option<&str>, steps: Vec<Value>) -> Result<Value, No>;
}

/// Why something was not done.
#[derive(Debug)]
pub enum No {
    /// The script hears of it, and may do something else.
    Refused(String),
    /// It ends here.
    Over(String),
}

/// A script that did not come to its end.
#[derive(Debug, Default)]
pub struct Broken {
    pub why: String,
    /// What it had printed until then.
    pub said: String,
}

impl From<String> for Broken {
    fn from(why: String) -> Broken {
        Broken { why, said: String::new() }
    }
}

/// What came of a script.
#[derive(Debug, Default, PartialEq)]
pub struct Done {
    /// The steps that nothing has asked for yet.
    pub steps: Vec<Value>,
    /// What it printed. Without that and without a step, the value of its last line.
    pub said: String,
}

enum Ask {
    Act(Vec<Value>),
    Read(Option<String>),
    Watch(Value),
    Over(Result<Done, Broken>),
}

/// To the thread that waits for the script, and back.
type Line = (Sender<Ask>, Receiver<Result<Value, No>>);

thread_local! {
    /// Where the script that runs on this thread asks, and gets its answers.
    static WORLD: RefCell<Option<Line>> = const { RefCell::new(None) };
}

/// On the global object, so that a script may use the same names for something of its own.
const BEFORE: &str = r#"
globalThis.eyeline = {steps: [], said: [], flush() { const steps = this.steps.splice(0); if (steps.length) ask("act", JSON.stringify(steps)) },
    of: one => one.id !== undefined ? {element: one.id} : one.at === undefined ? one : {x: one.x, y: one.y, window: one.window},
    at: (x, y) => typeof x === "string" ? {name: x} : Array.isArray(x) ? {x: x[0], y: x[1]} : typeof x === "object" ? eyeline.of(x) : y === undefined ? {element: x} : {x, y}};
eyeline.grid = x => Array.isArray(x) && x.length !== 2;
globalThis.act = action => { eyeline.steps.push(...[action].flat()) };
globalThis.click = (x, y, more) => eyeline.grid(x) ? act({type: "click", grid: x, rows: y, ...more}) : typeof x === "number" && typeof y === "number" ? act({type: "click", x, y, ...more}) : act({type: "click", ...eyeline.at(x), ...y});
globalThis.type = (x, y, text) => act(eyeline.grid(x) ? {type: "type", grid: x, rows: y, ...text} : y === undefined ? {type: "type", text: String(x)} :
    text === undefined ? {type: "type", ...eyeline.at(x), text: String(y)} : {type: "type", x, y, text: String(text)});
globalThis.key = (key, ...modifiers) => act({type: "key", key: String(key), modifiers: modifiers.flat()});
globalThis.wait = ms => act({type: "wait", ms});
globalThis.read = app => { eyeline.flush(); return JSON.parse(ask("read", app)) };
globalThis.watch = (seconds, app) => JSON.parse(ask("watch", JSON.stringify({seconds: +(seconds ?? NaN), app, steps: eyeline.steps.splice(0)})));
globalThis.print = (...all) => { eyeline.said.push(all.map(one => typeof one === "string" ? one : JSON.stringify(one)).join(" ")) };
globalThis.console = {log: print};
"#;

/// Run it, for `limit` at most.
pub fn run(script: &str, limit: Duration, world: &mut dyn World) -> Result<Done, Broken> {
    let is_over = Arc::new(AtomicBool::new(false));
    let done = begin(script, is_over.clone()).and_then(|(_, line)| wait_for(line, limit, world));
    // One that finds no end would else keep a core of this computer busy for as long as the connector runs.
    is_over.store(true, SeqCst);
    done
}

/// From the script, and back to it.
type Ends = (Receiver<Ask>, Sender<Result<Value, No>>);

fn begin(script: &str, is_over: Arc<AtomicBool>) -> Result<(JoinHandle<()>, Ends), Broken> {
    let (ask, asked) = mpsc::channel();
    let (answer, answers) = mpsc::channel();
    let script = script.to_owned();
    let work = move || {
        WORLD.set(Some((ask.clone(), answers)));
        drop(ask.send(Ask::Over(work_out(&script, &is_over))));
    };
    let thread = thread::Builder::new().name("script".into()).stack_size(STACK).spawn(work);
    Ok((thread.map_err(|e| e.to_string())?, (asked, answer)))
}

fn wait_for((asked, answer): Ends, limit: Duration, world: &mut dyn World) -> Result<Done, Broken> {
    let (began, mut over) = (Instant::now(), None);
    loop {
        let left = limit.saturating_sub(began.elapsed());
        let came = match asked.recv_timeout(left.min(THINKS)) {
            // Whatever the script made of it, that is why it ended.
            Ok(Ask::Over(done)) => return done.map_err(|broken| Broken { why: over.unwrap_or(broken.why), ..broken }),
            Ok(Ask::Act(steps)) => world.act(steps).map(|()| Value::Null),
            Ok(Ask::Read(app)) => world.read(app.as_deref()),
            Ok(Ask::Watch(what)) => {
                let steps = what["steps"].as_array().cloned().unwrap_or_default();
                world.watch(what["seconds"].as_f64().unwrap_or(WATCHES).max(1.0), what["app"].as_str(), steps)
            }
            Err(RecvTimeoutError::Timeout) if left > THINKS => {
                return Err(NO_END.to_string().into());
            }
            Err(RecvTimeoutError::Timeout) => {
                return Err("it took too long; do the rest in another call".to_string().into());
            }
            Err(RecvTimeoutError::Disconnected) => return Err("it broke off".to_string().into()),
        };
        if let Err(No::Over(why)) = &came {
            over = Some(why.clone());
        }
        drop(answer.send(came));
    }
}

/// Run this code, as long as somebody waits for it.
fn eval(context: &mut Context, code: &str, is_over: &AtomicBool) -> JsResult<JsValue> {
    let script = Script::parse(Source::from_bytes(code), None, context)?;
    let mut runs = pin!(script.evaluate_async_with_budget(context, TURN));
    while !is_over.load(SeqCst) {
        if let Poll::Ready(done) = runs.as_mut().poll(&mut task::Context::from_waker(Waker::noop())) {
            return done;
        }
    }
    Err(JsNativeError::error().with_message(LEFT_ALONE).into())
}

fn work_out(script: &str, is_over: &AtomicBool) -> Result<Done, Broken> {
    let mut context = Context::default();
    let limits = context.runtime_limits_mut();
    limits.set_loop_iteration_limit(LOOPS);
    limits.set_recursion_limit(DEEP);
    let wrong = |e: JsError| e.to_string();
    context.register_global_callable("ask".into(), 2, NativeFunction::from_fn_ptr(ask)).map_err(wrong)?;
    // Until everything that waits for something else has come to its end too.
    let mut run = |code: &str| {
        let last = eval(&mut context, code, is_over).map_err(wrong)?;
        context.run_jobs().map_err(wrong)?;
        let Some(promise) = last.as_object().and_then(|last| JsPromise::from_object(last.clone()).ok()) else {
            return Ok(last);
        };
        match promise.state() {
            PromiseState::Fulfilled(last) => Ok(last),
            PromiseState::Rejected(why) => Err(wrong(JsError::from_opaque(why))),
            PromiseState::Pending => Err("it waits for something that never comes".to_string()),
        }
    };
    run(BEFORE)?;
    let last = match run(script) {
        // Nothing of it has run yet. What waits for a step, or gives something back, does so inside a function.
        Err(why) if why.starts_with("SyntaxError") => match run(&format!("(async () => {{ {script}\n}})()")) {
            Err(still) if still.starts_with("SyntaxError") => Err(why),
            begun => begun,
        },
        last => last,
    };
    let mut said = words(&run("eyeline.said.join('\\n')")?);
    let last = match last {
        Ok(last) => last,
        Err(why) => return Err(Broken { why, said: cut(said) }),
    };
    let steps = words(&run("JSON.stringify(eyeline.steps)")?);
    let steps: Vec<Value> = serde_json::from_str(&steps).map_err(|e| e.to_string())?;
    let steps = match meant::in_cells(steps) {
        Ok(steps) => steps,
        Err(why) => return Err(Broken { why, said: cut(said) }),
    };
    if said.is_empty() && steps.is_empty() && !last.is_undefined() {
        said = last.as_string().map_or_else(|| last.display().to_string(), |_| words(&last));
    }
    Ok(Done { steps, said: cut(said) })
}

fn cut(mut said: String) -> String {
    if let Some((end, _)) = said.char_indices().nth(SAID) {
        said.truncate(end);
        said += " (the rest is left out)";
    }
    said
}

/// `ask("act", steps as JSON)`, and `ask("read", app)` and `ask("watch", all as JSON)`, which answer with JSON.
fn ask(_: &JsValue, given: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    let (what, with) = (words(given.get_or_undefined(0)), given.get_or_undefined(1));
    let wrong = |why: String| JsError::from(JsNativeError::error().with_message(why));
    let ask = match what.as_str() {
        "act" => Ask::Act(meant::in_cells(serde_json::from_str(&words(with)).unwrap_or_default()).map_err(wrong)?),
        "watch" => {
            let mut with: Value = serde_json::from_str(&words(with)).unwrap_or_default();
            if let Some(steps) = with["steps"].as_array_mut() {
                *steps = meant::in_cells(std::mem::take(steps)).map_err(wrong)?;
            }
            Ask::Watch(with)
        }
        _ => Ask::Read(with.as_string().map(|_| words(with))),
    };
    let gone = || Err(No::Over(LEFT_ALONE.into()));
    let answer = WORLD.with_borrow(|world| match world {
        Some((asks, answers)) if asks.send(ask).is_ok() => answers.recv().unwrap_or_else(|_| gone()),
        _ => gone(),
    });
    match answer {
        Ok(answer) => Ok(JsString::from(answer.to_string()).into()),
        Err(No::Refused(why)) => Err(JsNativeError::error().with_message(why).into()),
        // No script can catch this one.
        Err(No::Over(_)) => Err(RuntimeLimitError::LoopIteration.into()),
    }
}

fn words(value: &JsValue) -> String {
    value.as_string().map(|words| words.to_std_string_escaped()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Eight orders, one of which is open. It writes down what is done.
    #[derive(Default)]
    struct Orders {
        open: usize,
        did: Vec<Value>,
    }

    impl World for Orders {
        fn act(&mut self, steps: Vec<Value>) -> Result<(), No> {
            for step in steps {
                if step["name"] == "Forbidden" {
                    return Err(No::Refused("that is not there".into()));
                }
                if step["name"] == "New game" {
                    return Err(No::Over("the window looks different now".into()));
                }
                if let Some(order) = step["element"].as_u64() {
                    self.open = order as usize;
                }
                self.did.push(step);
            }
            Ok(())
        }

        fn read(&mut self, app: Option<&str>) -> Result<Value, No> {
            let elements: Vec<_> =
                (0..3).map(|i| json!({"id": i, "role": "button", "label": format!("Order {i}")})).collect();
            Ok(
                json!({"app": app, "text": format!("Order {}: {} euros", self.open, self.open * 60), "elements": elements}),
            )
        }

        fn watch(&mut self, seconds: f64, app: Option<&str>, steps: Vec<Value>) -> Result<Value, No> {
            self.act(steps)?;
            let at = |x: u64| json!({"at": 0.5, "x": x, "y": 20, "w": 9, "h": 9, "to": "white", "window": 7});
            Ok(json!({"text": format!("{seconds} s of {app:?}"), "changes": [at(10), at(50)]}))
        }
    }

    fn run(script: &str) -> Result<(Vec<Value>, String), String> {
        let done = super::run(script, Duration::from_secs(30), &mut Orders::default());
        done.map(|done| (done.steps, done.said)).map_err(|broken| broken.why)
    }

    #[test]
    fn a_script_goes_through_a_list_and_looks_after_every_step() {
        let mut orders = Orders::default();
        let script = r#"for (const one of read("Orders").elements) { click(one); const price = +read("Orders").text.match(/: (\d+)/)[1];
            click(price < 100 ? "Approve" : "Hold") } print(read().app)"#;
        let done = super::run(script, Duration::from_secs(30), &mut orders).unwrap();
        assert_eq!(done, Done { steps: vec![], said: "null".into() });
        let did: Vec<_> = orders.did.iter().map(|step| step["name"].as_str().unwrap_or("open")).collect();
        assert_eq!(did, ["open", "Approve", "open", "Approve", "open", "Hold"]);
    }

    /// A place out of a list of places, and several steps at once: `const pad = [[690, 228], [762, 228]]; click(pad[1])`.
    #[test]
    fn a_place_may_be_a_pair_and_steps_may_come_in_a_list() {
        let click = |x: u64, y: u64| json!({"type": "click", "x": x, "y": y});
        let steps = |script: &str| run(script).unwrap().0;
        assert_eq!(steps("const pad = [[6, 2], [7, 3]]; for (const at of pad) click(at)"), [click(6, 2), click(7, 3)]);
        assert_eq!(steps("type([6, 2], 8)"), [json!({"type": "type", "x": 6, "y": 2, "text": "8"})]);
        let list = r#"act([{type: "click", x: 6, y: 2}, {type: "key", key: "8"}])"#;
        assert_eq!(steps(list), [click(6, 2), json!({"type": "key", "key": "8"})]);
        assert_eq!(steps("type([0, 0, 40, 20], ['.4'])"), [json!({"type": "type", "x": 30.0, "y": 10.0, "text": "4"})]);
    }

    #[test]
    fn a_script_looks_on_after_its_steps_and_presses_what_has_changed() {
        let mut orders = Orders::default();
        let script = r#"click("Start"); const seen = watch(3, "Games"); print(seen.text);
            for (const one of seen.changes) if (one.to === "white") click(one, {count: 2}); print(watch().text)"#;
        let done = super::run(script, Duration::from_secs(30), &mut orders).unwrap();
        assert_eq!((done.steps.len(), done.said.as_str()), (0, "3 s of Some(\"Games\")\n5 s of None"));
        let click = |x: u64| json!({"type": "click", "x": x, "y": 20, "window": 7, "count": 2});
        assert_eq!(orders.did, [json!({"type": "click", "name": "Start"}), click(10), click(50)]);
        // A time in quotes is one too.
        let all = "print(watch('12').text, watch(null).text, watch('soon').text)";
        assert_eq!(run(all).unwrap().1, "12 s of None 5 s of None 5 s of None");
        let refused = super::run("click('Forbidden'); watch(1)", Duration::from_secs(30), &mut orders);
        assert!(refused.unwrap_err().why.contains("that is not there"));
    }

    #[test]
    fn a_step_that_is_refused_ends_the_script() {
        let mut orders = Orders::default();
        let why = super::run(
            "click('Order'); click('Forbidden'); read(); click('Order')",
            Duration::from_secs(30),
            &mut orders,
        );
        assert!(why.unwrap_err().why.contains("that is not there"));
        assert_eq!(orders.did.len(), 1);
        let forever = "for (;;) { wait(1); read() }";
        let began = Instant::now();
        assert!(super::run(forever, Duration::from_millis(300), &mut orders).unwrap_err().why.contains("too long"));
        assert!(began.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_window_that_looks_different_ends_the_script_whatever_it_catches_and_what_it_printed_is_kept() {
        let mut orders = Orders::default();
        let script = "print('one'); for (;;) { try { click('Order'); click('New game'); read() } catch (e) { print('caught') } finally { click('Hold') } }";
        let began = Instant::now();
        let broken = super::run(script, Duration::from_secs(30), &mut orders).unwrap_err();
        assert_eq!((broken.said.as_str(), orders.did.len()), ("one", 1));
        assert_eq!(broken.why, "the window looks different now");
        assert!(began.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_script_works_something_out_and_takes_the_steps() {
        let script = "const click = 1; for (let i = 0; i < 3; i++) type(10 + 40 * i, 20, i * i); type('end'); key('s', 'meta'); wait(5)";
        let (steps, said) = run(script).unwrap();
        assert_eq!(steps[2], json!({"type": "type", "x": 90, "y": 20, "text": "4"}));
        assert_eq!(steps[3], json!({"type": "type", "text": "end"}));
        assert_eq!(steps[4], json!({"type": "key", "key": "s", "modifiers": ["meta"]}));
        assert_eq!((steps.len(), said.as_str()), (6, ""));
        assert_eq!(
            run("click(1, 2, {count: 2}); click('Send', {role: 'tab'}); click(17); type('To', 'Kim')").unwrap().0,
            [
                json!({"type": "click", "x": 1, "y": 2, "count": 2}),
                json!({"type": "click", "name": "Send", "role": "tab"}),
                json!({"type": "click", "element": 17}),
                json!({"type": "type", "name": "To", "text": "Kim"}),
            ]
        );
    }

    #[test]
    fn a_script_can_also_only_tell_what_comes_out() {
        assert_eq!(
            run("print('sum', [45, 18].reduce((a, b) => a + b)); console.log({a: 1})").unwrap(),
            (vec![], "sum 63\n{\"a\":1}".into())
        );
        assert_eq!(run("45 + 18").unwrap().1, "63");
        assert_eq!(run("let quiet = 1;").unwrap(), (vec![], String::new()));
        assert!(run("print('a'.repeat(19000))").unwrap().1.ends_with("a (the rest is left out)"));
    }

    #[test]
    fn a_script_may_wait_for_its_steps_and_give_something_back() {
        let typed = |texts: &[&str]| {
            texts.iter().map(|text| json!({"type": "type", "x": 1, "y": 2, "text": text})).collect::<Vec<_>>()
        };
        let each = "for (const one of [5, 3]) await act({type: 'type', x: 1, y: 2, text: String(one)}); // that is all";
        assert_eq!(run(each).unwrap(), (typed(&["5", "3"]), String::new()));
        let all = "const go = async one => { await wait(1); await type(1, 2, one) }; await Promise.all([1, 2].map(go)); print('sum', 3)";
        let (steps, said) = run(all).unwrap();
        assert_eq!((steps.len(), said.as_str()), (4, "sum 3"));
        assert_eq!(
            run("(async () => { await type(1, 2, 7) })()").unwrap().0,
            typed(&["7"]),
            "without an await before it"
        );
        assert_eq!(run("const now = await read('Orders'); return now.text").unwrap().1, "Order 0: 0 euros");
        // What goes wrong in it is told as in any other, and nothing is done twice.
        let mut orders = Orders::default();
        let mut whole = |script: &str| super::run(script, Duration::from_secs(30), &mut orders).unwrap_err().why;
        assert!(whole("await click('Order'); await read(); await nobody()").contains("nobody"));
        assert!(whole("await click('Forbidden'); await read()").contains("that is not there"));
        let caught = "for (;;) { try { await click('New game'); await read() } catch (e) { print('caught') } }";
        assert_eq!(whole(caught), "the window looks different now");
        assert!(whole("await new Promise(() => {})").contains("never comes"));
        assert!(whole("await let a = ;").contains("SyntaxError"));
        assert_eq!(orders.did.len(), 1);
    }

    #[test]
    fn a_script_that_goes_wrong_ends_and_says_why() {
        assert!(run("let a = ;").unwrap_err().contains("SyntaxError"));
        assert!(run("nobody()").unwrap_err().contains("nobody"));
        assert!(run("const f = () => f(); f()").is_err());
        assert!(run("while (true) {}").is_err());
    }

    /// The case that made this necessary: in its head an AI needed 25 seconds.
    #[test]
    fn a_whole_board_takes_no_time() {
        let script = r#"
            const g = "210509340008000701000018265009300072471000900020090604030080000790132000002675400".split("").map(Number);
            const fits = (i, n) => { for (let j = 0; j < 81; j++) if (g[j] === n && ((j / 9 | 0) === (i / 9 | 0) || j % 9 === i % 9 ||
                ((j / 27 | 0) === (i / 27 | 0) && (j % 9 / 3 | 0) === (i % 9 / 3 | 0)))) return false; return true };
            const open = g.flatMap((n, i) => n ? [] : [i]);
            const solve = () => { const i = g.indexOf(0); if (i < 0) return true;
                for (let n = 1; n < 10; n++) if (fits(i, n)) { g[i] = n; if (solve()) return true; g[i] = 0 } return false };
            solve(); for (const i of open) type(93 + i % 9 * 66, 103 + (i / 9 | 0) * 66, g[i]); print(g.join(""))"#;
        let (steps, said) = run(script).unwrap();
        assert_eq!(said, "217569348658423791943718265869341572471256983325897614536984127794132856182675439");
        assert_eq!((steps.len(), &steps[0]), (43, &json!({"type": "type", "x": 225, "y": 103, "text": "7"})));
    }

    /// A board that was read wrong, for instance, with a search that calls itself.
    #[test]
    fn a_script_without_an_end_stops_when_nobody_waits_for_it_any_more() {
        let endless = "const go = deep => { for (const one of [1, 2, 3]) if (deep < 60) go(deep + 1) }; go(0)";
        let is_over = Arc::new(AtomicBool::new(false));
        let (thread, line) = begin(endless, is_over.clone()).unwrap();
        let why = wait_for(line, Duration::from_millis(300), &mut Orders::default()).unwrap_err().why;
        assert!(why.starts_with("it took too long") && !thread.is_finished(), "{why}");
        is_over.store(true, SeqCst);
        let began = Instant::now();
        while !thread.is_finished() {
            assert!(began.elapsed() < Duration::from_secs(5), "it still runs");
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// As it writes it now: the board once as it reads it, and one step for all cells that were open.
    #[test]
    fn a_board_is_read_once_and_filled_with_one_step() {
        let script = r#"const board = ["21.5.934.", "..8...7.1", "....18265", "..93...72", "471...9..", ".2..9.6.4", ".3..8....", "79.132...", "..26754.."];
            const g = board.map(row => [...row]), fits = (r, c, n) => { for (let i = 0; i < 9; i++)
                if (g[r][i] == n || g[i][c] == n || g[r - r % 3 + (i / 3 | 0)][c - c % 3 + i % 3] == n) return false; return true };
            const solve = () => { for (let r = 0; r < 9; r++) for (let c = 0; c < 9; c++) if (g[r][c] == ".") {
                for (const n of "123456789") if (fits(r, c, n)) { g[r][c] = n; if (solve()) return true } g[r][c] = "."; return false } return true };
            if (solve()) type([60, 70, 654, 664], board.map((row, r) => [...row].map((one, c) => one == "." ? g[r][c] : "."))); else print("no solution")"#;
        let (steps, said) = run(script).unwrap();
        assert_eq!((steps.len(), said.as_str()), (43, ""));
        assert_eq!(steps[0], json!({"type": "type", "x": 225.0, "y": 103.0, "text": "7"}));
        assert_eq!(steps[42], json!({"type": "type", "x": 621.0, "y": 631.0, "text": "9"}));
        let misread = script.replace("21.5.934.", "2165.934.");
        assert_eq!(run(&misread).unwrap(), (vec![], "no solution".into()));
        let why = run("type([0, 0, 90, 90], ['12', '3'])").unwrap_err();
        assert!(why.contains("row 2 has 1, the first one 2"), "{why}");
        // Between two looks too, and with what else belongs to each of them.
        let mut orders = Orders::default();
        let script = "try { type([0, 0, 90], ['12']); read() } catch (e) { print(e.message) } click([0, 0, 20, 10], ['.x'], {window: 7}); watch(1)";
        let done = super::run(script, Duration::from_secs(30), &mut orders).unwrap();
        assert!(done.said.starts_with("grid must be [left, top, right, bottom]"), "{}", done.said);
        assert_eq!(orders.did, [json!({"type": "click", "x": 15.0, "y": 5.0, "window": 7})]);
    }
}
