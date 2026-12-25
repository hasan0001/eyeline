//! Runs the small scripts in which an AI works something out, or goes through a list by itself. In its head it would think about
//! a puzzle for half a minute, and with one call for each step it would look and think again after every one.
//!
//! A script sees only what the AI has written into it, and what stands in the windows that it asks for. It has no files, no
//! network and nothing else of this computer, so nobody has to be asked before it runs.

use boa_engine::builtins::promise::PromiseState;
use boa_engine::error::RuntimeLimitError;
use boa_engine::object::builtins::JsPromise;
use boa_engine::{Context, JsArgs, JsError, JsNativeError, JsResult, JsString, JsValue, NativeFunction, Source};
use serde_json::Value;
use std::cell::RefCell;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

/// Whoever thinks for longer without a step has written a script that finds no end.
const THINKS: Duration = Duration::from_secs(5);
const LOOPS: u64 = 50_000_000;
const DEEP: usize = 4000;
const STACK: usize = 64 << 20;
/// In letters: the most that goes back to the AI of what a script prints.
const SAID: usize = 12_000;

/// What a script can do besides thinking.
pub trait World {
    /// Take these steps now.
    fn act(&mut self, steps: Vec<Value>) -> Result<(), No>;
    /// What stands in the window of this app, or in the one in front, once it has come to rest.
    fn read(&mut self, app: Option<&str>) -> Result<Value, No>;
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
    at: (x, y) => typeof x === "string" ? {name: x} : typeof x === "object" ? {element: x.id} : y === undefined ? {element: x} : {x, y}};
globalThis.act = action => { eyeline.steps.push(action) };
globalThis.click = (x, y, more) => typeof x === "number" && typeof y === "number" ? act({type: "click", x, y, ...more}) : act({type: "click", ...eyeline.at(x), ...y});
globalThis.type = (x, y, text) => act(y === undefined ? {type: "type", text: String(x)} :
    text === undefined ? {type: "type", ...eyeline.at(x), text: String(y)} : {type: "type", x, y, text: String(text)});
globalThis.key = (key, ...modifiers) => act({type: "key", key: String(key), modifiers: modifiers.flat()});
globalThis.wait = ms => act({type: "wait", ms});
globalThis.read = app => { eyeline.flush(); return JSON.parse(ask("read", app)) };
globalThis.print = (...all) => { eyeline.said.push(all.map(one => typeof one === "string" ? one : JSON.stringify(one)).join(" ")) };
globalThis.console = {log: print};
"#;

/// Run it, for `limit` at most.
pub fn run(script: &str, limit: Duration, world: &mut dyn World) -> Result<Done, Broken> {
    let began = Instant::now();
    let (ask, asked) = mpsc::channel();
    let (answer, answers) = mpsc::channel();
    let script = script.to_owned();
    // What runs too long is left to its limits. Nobody waits for it, and nobody answers it any more.
    let mut over = None;
    let work = move || {
        WORLD.set(Some((ask.clone(), answers)));
        drop(ask.send(Ask::Over(work_out(&script))));
    };
    thread::Builder::new().name("script".into()).stack_size(STACK).spawn(work).map_err(|e| e.to_string())?;
    loop {
        let left = limit.saturating_sub(began.elapsed());
        let came = match asked.recv_timeout(left.min(THINKS)) {
            // Whatever the script made of it, that is why it ended.
            Ok(Ask::Over(done)) => return done.map_err(|broken| Broken { why: over.unwrap_or(broken.why), ..broken }),
            Ok(Ask::Act(steps)) => world.act(steps).map(|()| Value::Null),
            Ok(Ask::Read(app)) => world.read(app.as_deref()),
            Err(RecvTimeoutError::Timeout) if left > THINKS => {
                return Err("it found no end within 5 seconds".to_string().into());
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

fn work_out(script: &str) -> Result<Done, Broken> {
    let mut context = Context::default();
    let limits = context.runtime_limits_mut();
    limits.set_loop_iteration_limit(LOOPS);
    limits.set_recursion_limit(DEEP);
    let wrong = |e: JsError| e.to_string();
    context.register_global_callable("ask".into(), 2, NativeFunction::from_fn_ptr(ask)).map_err(wrong)?;
    // Until everything that waits for something else has come to its end too.
    let mut run = |code: &str| {
        let last = context.eval(Source::from_bytes(code)).map_err(wrong)?;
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

/// `ask("act", steps as JSON)` and `ask("read", app)`, which answers with JSON.
fn ask(_: &JsValue, given: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    let (what, with) = (words(given.get_or_undefined(0)), given.get_or_undefined(1));
    let ask = match what.as_str() {
        "act" => Ask::Act(serde_json::from_str(&words(with)).unwrap_or_default()),
        _ => Ask::Read(with.as_string().map(|_| words(with))),
    };
    let gone = || Err(No::Over("nobody waits for it any more".into()));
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
}
