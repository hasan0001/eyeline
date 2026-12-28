//! The engine's client against a stand-in on this computer, over real connections.

use super::fakes::{key, ms, open_app, text, thing};
use crate::{
    Deed, Engine, EngineHands, EngineScreen, Halt, Handled, Hands, Known, News, Outcome, Screen, Sight, System, Things,
};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// A question that came to the engine: its first line, its headers and what it holds.
#[derive(Clone, Debug)]
struct Asked {
    line: String,
    headers: String,
    body: Value,
}

/// Answers with these, one after the other, and then with the last one again.
type Replies = Arc<Mutex<Vec<(u16, String)>>>;

struct FakeEngine {
    address: SocketAddr,
    replies: Replies,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl FakeEngine {
    /// Nobody listens yet.
    fn closed() -> FakeEngine {
        let address = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        FakeEngine { address, replies: Arc::default(), asked: Arc::default() }
    }

    fn open(replies: &[(u16, &str)]) -> FakeEngine {
        let engine = FakeEngine::closed();
        engine.replies(replies);
        engine.opener()();
        engine
    }

    /// What it takes to let it begin, also from another thread.
    fn opener(&self) -> impl Fn() + Send + Sync + 'static {
        let (address, replies, asked) = (self.address, self.replies.clone(), self.asked.clone());
        move || {
            let door = TcpListener::bind(address).unwrap();
            let (replies, asked) = (replies.clone(), asked.clone());
            thread::spawn(move || door.incoming().for_each(|stream| answer(stream.unwrap(), &replies, &asked)));
        }
    }

    fn replies(&self, replies: &[(u16, &str)]) {
        *self.replies.lock().unwrap() = replies.iter().map(|(status, body)| (*status, body.to_string())).collect();
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }

    fn engine(&self, token: impl Fn() -> Option<String> + Send + Sync + 'static) -> Engine {
        Engine::at(self.address.ip().to_string(), self.address.port(), token)
    }

    fn hands(&self, system: System) -> (EngineHands, News_) {
        let (news, tell) = News_::new();
        let mut hands = EngineHands::on(system, self.engine(|| Some("t".into())), tell);
        hands.patience = ms(200);
        (hands, news)
    }
}

fn answer(mut stream: TcpStream, replies: &Replies, asked: &Mutex<Vec<Asked>>) {
    let (mut raw, mut some) = (String::new(), [0; 4096]);
    let question = loop {
        let count = stream.read(&mut some).unwrap();
        raw += std::str::from_utf8(&some[..count]).unwrap();
        let Some((head, body)) = raw.split_once("\r\n\r\n") else { continue };
        let length = head.lines().find_map(|line| line.strip_prefix("Content-Length: ")).unwrap_or("0");
        if body.len() >= length.parse().unwrap() {
            let (line, headers) = head.split_once("\r\n").unwrap();
            let line = line.trim_end_matches(" HTTP/1.1").to_string();
            break Asked { line, headers: headers.into(), body: serde_json::from_str(body).unwrap_or_default() };
        }
    };
    asked.lock().unwrap().push(question);
    let (status, body) = {
        let mut replies = replies.lock().unwrap();
        if replies.len() > 1 { replies.remove(0) } else { replies[0].clone() }
    };
    if status == 0 {
        // It says nothing until the other side has gone.
        return drop(stream.read(&mut some));
    }
    let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nX-Seq: 7\r\n\r\n", body.len());
    stream.write_all((head + &body).as_bytes()).unwrap();
}

/// What comes back to the conversation.
struct News_(Receiver<News>);

impl News_ {
    fn new() -> (News_, parts::Tell<News>) {
        let (send, receive) = channel();
        let send = Mutex::new(send);
        (News_(receive), Arc::new(move |news| drop(send.lock().unwrap().send(news))))
    }

    fn next(&self) -> News {
        self.0.recv_timeout(Duration::from_secs(5)).expect("an answer")
    }

    fn known(&self) -> Known {
        match self.next() {
            News::Known { known, .. } => known,
            other => panic!("{other:?}"),
        }
    }

    fn outcome(&self) -> Outcome {
        match self.next() {
            News::Acted { outcome, .. } => outcome,
            other => panic!("{other:?}"),
        }
    }
}

const DID: &str = r#"{"ok":true,"did":[{"by":"background","result":"done"}]}"#;

#[test]
fn sees_what_can_be_clicked() {
    let engine = FakeEngine::open(&[(
        200,
        r#"{"app":"Mail","window":"Inbox","picture":{"w":1280,"h":720},"elements":[{"id":17,"role":"button","label":"Archive",
        "value":null,"x":554,"y":85,"w":80,"h":26,"enabled":true,"focused":false}]}"#,
    )]);
    let (mut hands, news) = engine.hands(System::Mac);
    hands.look(7);
    let archive = crate::Thing { x: 554.0, y: 85.0, w: 80.0, h: 26.0, ..thing(17, "button", "Archive") };
    let picture = Some(crate::Extent { w: 1280.0, h: 720.0 });
    let things = Things { app: text("Mail"), elements: vec![archive], picture, ..Things::default() };
    assert_eq!(news.next(), News::Things { id: 7, things: Some(things) });
    let asked = &engine.asked()[0];
    assert_eq!(asked.line, "GET /elements?preset=claude");
    assert!(asked.headers.contains("Authorization: Bearer t\r\n"), "{}", asked.headers);
    assert!(asked.headers.contains("X-Eyeline-Client: Eyeline Bar\r\n") && !asked.headers.contains("Origin"));
    engine.replies(&[(409, r#"{"error":"no window"}"#)]);
    hands.look(8);
    assert_eq!(news.next(), News::Things { id: 8, things: None });
    engine.replies(&[(200, r#"{"app":"Übersicht & Co","elements":[]}"#)]);
    hands.look_in(9, "Übersicht & Co");
    let things = Things { app: text("Übersicht & Co"), ..Things::default() };
    assert_eq!(news.next(), News::Things { id: 9, things: Some(things) });
    let line = &engine.asked().last().unwrap().line.clone();
    assert_eq!(line, "GET /elements?preset=claude&app=%C3%9Cbersicht%20%26%20Co");
}

#[test]
fn hears_what_the_ai_has_done() {
    let engine = FakeEngine::open(&[(
        200,
        r#"{"done":[{"doing":"click","app":"Mail","role":"button","label":"Archive","worked":true},
        {"doing":"key","app":"Mail","key":"k","modifiers":["meta"],"worked":true},{"doing":"type","app":"Mail","worked":false}]}"#,
    )]);
    let (mut hands, news) = engine.hands(System::Mac);
    hands.handled(3, Duration::from_millis(2500));
    let one = |doing: &str, worked| Handled { doing: text(doing), app: text("Mail"), worked, ..Handled::default() };
    let done = vec![
        Handled { role: Some(text("button")), label: Some(text("Archive")), ..one("click", true) },
        Handled { key: Some(text("k")), modifiers: vec![text("meta")], ..one("key", true) },
        one("type", false),
    ];
    assert_eq!(news.next(), News::Handled { id: 3, done });
    assert_eq!(engine.asked()[0].line, "GET /done?within=2500");
    // An older engine does not know the question.
    engine.replies(&[(404, r#"{"error":"not found"}"#)]);
    hands.handled(4, Duration::from_secs(1));
    assert_eq!(news.next(), News::Handled { id: 4, done: Vec::new() });
}

fn sent(system: System, deeds: &[(Deed, Option<&str>)]) -> Vec<Value> {
    let engine = FakeEngine::open(&[(200, DID)]);
    let (mut hands, news) = engine.hands(system);
    for ((deed, app), id) in deeds.iter().zip(1..) {
        hands.act(id, deed, *app);
        assert_eq!(news.next(), News::Acted { id, outcome: Outcome::Done });
    }
    engine.asked().into_iter().map(|asked| asked.body).collect()
}

#[test]
fn stops_and_lifts_arrive_in_their_order() {
    let engine = FakeEngine::open(&[(200, r#"{"ok":true}"#)]);
    let (mut hands, news) = engine.hands(System::Mac);
    hands.halt(Halt::Talk);
    hands.halt(Halt::Everything);
    hands.halt(Halt::Task("a".into()));
    hands.lift(7);
    assert_eq!(news.next(), News::Lifted { id: 7, done: true });
    let asked = engine.asked();
    assert!(asked.iter().all(|asked| asked.line == "POST /halt" && asked.headers.contains("X-Eyeline-Session: bar")));
    let bodies: Vec<Value> = asked.into_iter().map(|asked| asked.body).collect();
    let lift = [json!({"off": true}), json!({"task": "", "off": true})];
    assert_eq!(bodies[..3], [json!({"task": ""}), json!({}), json!({"task": "a"})]);
    assert_eq!(bodies[3..], lift);
}

/// Right after one another, and nothing else gets between them.
#[test]
fn what_ends_the_old_work_lets_the_new_begin() {
    let engine = FakeEngine::open(&[(200, r#"{"ok":true}"#)]);
    let (mut hands, news) = engine.hands(System::Mac);
    hands.break_off(3);
    hands.halt(Halt::Talk);
    assert_eq!(news.next(), News::Lifted { id: 3, done: true });
    hands.lift(4);
    assert_eq!(news.next(), News::Lifted { id: 4, done: true });
    let bodies: Vec<Value> = engine.asked().into_iter().map(|asked| asked.body).collect();
    let free = json!({"task": "", "off": true});
    assert_eq!(bodies, [json!({"task": ""}), free.clone(), json!({"task": ""}), json!({"off": true}), free]);

    let (mut hands, news) = FakeEngine::closed().hands(System::Mac);
    hands.break_off(5);
    assert_eq!(news.next(), News::Lifted { id: 5, done: true }, "nothing goes on where no engine is");
    let silent = FakeEngine::open(&[(0, "")]);
    let (mut hands, news) = silent.hands(System::Mac);
    let start = Instant::now();
    hands.break_off(6);
    assert_eq!(news.next(), News::Lifted { id: 6, done: false });
    assert!(start.elapsed() < ms(900), "one that says nothing is not waited for");
}

#[test]
fn tells_that_they_speak() {
    let engine = FakeEngine::open(&[(200, r#"{"ok":true}"#)]);
    let (mut hands, _news) = engine.hands(System::Mac);
    hands.they_speak();
    let start = Instant::now();
    while engine.asked().is_empty() && start.elapsed() < Duration::from_secs(5) {
        thread::sleep(ms(5));
    }
    let asked = engine.asked().remove(0);
    assert_eq!(asked.line, "POST /changes/end");
    assert!(asked.headers.contains("X-Eyeline-Session: bar") && asked.headers.contains("Authorization: Bearer t"));
}

#[test]
fn a_lift_is_only_waited_for_where_an_engine_is() {
    let (mut hands, news) = FakeEngine::closed().hands(System::Mac);
    let start = Instant::now();
    hands.lift(1);
    assert_eq!(news.next(), News::Lifted { id: 1, done: true }, "nothing is stopped there");
    assert!(start.elapsed() < ms(1500));
    let silent = FakeEngine::open(&[(0, "")]);
    let (mut hands, news) = silent.hands(System::Mac);
    let start = Instant::now();
    hands.lift(2);
    assert_eq!(news.next(), News::Lifted { id: 2, done: false });
    assert!(start.elapsed() < ms(2500));
}

#[test]
fn asks_for_one_thing_at_a_time() {
    let mail = Some("com.apple.mail");
    let sent = sent(
        System::Mac,
        &[
            (Deed::Click(thing(17, "button", "Archive")), mail),
            (open_app("Notes"), mail),
            (Deed::OpenFolder(text("/Users/me/Ads")), None),
            (Deed::Scroll(-10), mail),
            (key("t", &["meta"]), mail),
            (Deed::Type(text("hello")), mail),
        ],
    );
    let expected = [
        json!({"type": "click", "element": 17}),
        json!({"type": "open_app", "app": "Notes", "front": true}),
        json!({"type": "open", "path": "/Users/me/Ads", "front": true}),
        json!({"type": "scroll", "dy": -10, "app": "com.apple.mail"}),
        json!({"type": "key", "key": "t", "modifiers": ["meta"], "app": "com.apple.mail"}),
        json!({"type": "type", "text": "hello", "app": "com.apple.mail"}),
    ];
    assert_eq!(sent, expected);
}

/// There the engine counts the notches of the wheel, and Windows not more than 273 at once.
#[test]
fn scrolls_as_far_on_windows_and_linux_as_on_a_mac() {
    let deeds = [10, -10, 3, 1, -1000].map(|steps| (Deed::Scroll(steps), Some("chrome")));
    let by = |dy: i32| json!({"type": "scroll", "dy": dy, "app": "chrome"});
    let expected = [by(4), by(-4), by(1), by(1), json!([by(-250), by(-150)])];
    assert_eq!(sent(System::Windows, &deeds), expected);
    assert_eq!(sent(System::Linux, &deeds), expected);
}

#[test]
fn tells_what_only_the_person_can_change() {
    let off = "I may not click or type yet. You can allow it in the Eyeline window.";
    let busy = "You are busy there, so I left it alone.";
    let secret = "That is a password field, so please type it yourself.";
    for (status, reason, told) in [
        (403, "the owner has not let AIs use the mouse and keyboard; they can, in the Eyeline window", off),
        (403, "eyeline is paused; its owner has to resume it", "Eyeline is paused."),
        (423, "eyeline is paused by its owner", "Eyeline is paused."),
        (409, "the owner is using the mouse or keyboard right now; try again in a few seconds", busy),
        (409, "a password field has the keyboard", secret),
    ] {
        let engine = FakeEngine::open(&[(status, &json!({"ok": false, "error": reason}).to_string())]);
        let (mut hands, news) = engine.hands(System::Mac);
        hands.act(1, &Deed::Scroll(3), None);
        assert_eq!(news.outcome(), Outcome::Refused(told.into()), "{reason}");
    }
}

#[test]
fn leaves_other_trouble_to_the_ai() {
    let engine = FakeEngine::open(&[(409, r#"{"error":"that control is no longer there"}"#)]);
    let (mut hands, news) = engine.hands(System::Mac);
    hands.act(1, &Deed::Scroll(3), None);
    assert_eq!(news.outcome(), Outcome::Failed(text("that control is no longer there")));
    assert_eq!(engine.asked().len(), 1, "nothing is tried twice: it may have worked");

    let (mut hands, news) = FakeEngine::closed().hands(System::Mac);
    hands.act(1, &Deed::Scroll(3), None);
    assert_eq!(news.outcome(), Outcome::Failed(text("Eyeline does not answer.")));
}

#[test]
fn asks_whether_the_engine_knows_an_order() {
    let steps = json!([{"type": "open", "path": "/Users/me/Ads", "front": true}, {"type": "wait", "ms": 200}]);
    let engine = FakeEngine::open(&[(
        200,
        &json!({"id": 7, "steps": steps, "doing": "Opening Ads", "done": "opened the folder Ads", "rest": "and count",
            "hint": "(This worked\nbefore.)"})
        .to_string(),
    )]);
    let (mut hands, news) = engine.hands(System::Mac);
    hands.order(3, "Open “Ads” and count", Some("com.apple.mail"), false);
    let known = Known {
        again: false,
        steps: steps.as_array().unwrap().clone(),
        doing: text("Opening Ads"),
        done: text("opened the folder Ads"),
        rest: text("and count"),
        hint: Some(text("(This worked before.)")),
        more: false,
    };
    assert_eq!(news.next(), News::Known { id: 3, known });
    let asked = &engine.asked()[0];
    assert_eq!(asked.line, "POST /order");
    assert_eq!(
        asked.body,
        json!({"text": "Open “Ads” and count", "front": "com.apple.mail", "is_over": false, "presses": true})
    );
    assert!(asked.headers.contains("Authorization: Bearer t\r\n") && asked.headers.contains("X-Eyeline-Session: bar"));

    // What was pressed in the pause was right, and nobody has to read that.
    engine.replies(&[(200, r#"{"steps":[{"type":"wait","ms":1}],"doing":"Done","done":"nothing more","rest":""}"#)]);
    hands.order(4, "the ads", None, true);
    let right = news.known();
    assert_eq!((right.steps.len(), right.doing.as_str(), right.done.as_str()), (1, "", ""));

    engine.replies(&[(200, r#"{"more":true}"#), (200, "{}"), (200, "what"), (500, "{}")]);
    hands.order(4, "Open", None, true);
    assert!(news.known().more);
    assert_eq!(engine.asked()[2].body, json!({"text": "Open", "front": null, "is_over": true, "presses": true}));
    for id in 5..8 {
        hands.order(id, "Open", None, true);
        let known = news.known();
        assert!(!known.more && known.steps.is_empty() && known.hint.is_none());
    }
}

/// It may still search for a file, or hang.
#[test]
fn nobody_waits_long_for_what_the_engine_knows() {
    let engine = FakeEngine::open(&[(0, "")]);
    let (mut hands, news) = engine.hands(System::Mac);
    let start = Instant::now();
    hands.order(1, "Open Ads", None, true);
    assert!(news.known().steps.is_empty());
    assert!((ms(400)..ms(1500)).contains(&start.elapsed()));

    let (mut hands, news) = FakeEngine::closed().hands(System::Mac);
    hands.patience = Duration::from_secs(3);
    let start = Instant::now();
    hands.order(1, "Open Ads", None, true);
    assert!(news.known().steps.is_empty());
    assert!(start.elapsed() < ms(400), "without an engine there is nothing to wait for");
}

#[test]
fn an_older_engine_is_not_asked_again_and_again() {
    for status in [404, 405] {
        let engine = FakeEngine::open(&[(status, r#"{"error":"not found"}"#)]);
        let client = engine.engine(|| None);
        let (news, tell) = News_::new();
        let mut hands = EngineHands::on(System::Mac, client.clone(), tell);
        for id in 1..4 {
            hands.order(id, "Open Ads", None, true);
            assert_eq!(news.known(), Known { doing: String::new(), ..Known::default() });
        }
        hands.learn("Open Ads", "Done.");
        hands.wrong(false);
        hands.order(4, "Open Ads", None, true);
        news.known();
        assert_eq!(engine.asked().len(), 1, "{status}");
        *client.is_old.lock().unwrap() = Some(Instant::now() - Duration::from_secs(61));
        hands.order(5, "Open Ads", None, true);
        news.known();
        assert_eq!(engine.asked().len(), 2, "after a minute");
    }
}

#[test]
fn a_new_engine_is_asked_at_once() {
    let engine = FakeEngine::closed();
    engine.replies(&[(200, r#"{"more":true}"#)]);
    let client = engine.engine(|| None);
    *client.is_old.lock().unwrap() = Some(Instant::now());
    let (news, tell) = News_::new();
    let mut hands = EngineHands::on(System::Mac, client, tell);
    hands.patience = Duration::ZERO;
    // The old one has gone.
    hands.look(1);
    assert_eq!(news.next(), News::Things { id: 1, things: None });
    engine.opener()();
    hands.order(2, "Open Ads", None, false);
    assert!(news.known().more);
}

/// Each belongs to what was said before the next question.
#[test]
fn what_is_learnt_and_what_was_wrong_arrive_before_the_next_question() {
    // It takes its time over the first one.
    let engine = FakeEngine::open(&[(0, ""), (200, r#"{"learnt":true}"#), (200, "{}")]);
    let (mut hands, news) = engine.hands(System::Mac);
    hands.wrong(false);
    hands.learn("Open Ads", "Done.");
    hands.order(1, "And now?", None, true);
    news.known();
    assert!(hands.has_learnt());
    hands.wrong(true);
    hands.order(2, "And now?", None, true);
    news.known();
    assert!(!hands.has_learnt());
    let asked: Vec<(String, Value)> = engine.asked().into_iter().map(|asked| (asked.line, asked.body)).collect();
    let question = (text("POST /order"), json!({"text": "And now?", "front": null, "is_over": true, "presses": true}));
    let expected = [
        (text("POST /order/wrong"), json!({})),
        (text("POST /order/learn"), json!({"text": "Open Ads", "reply": "Done."})),
        question.clone(),
        (text("POST /order/wrong"), json!({"all": true})),
        question,
    ];
    assert_eq!(asked, expected);
}

#[test]
fn the_steps_of_an_order_go_out_at_once_and_the_ai_hears_how_far_they_came() {
    let steps = vec![
        json!({"type": "open_app", "app": "Notes"}),
        json!({"type": "type", "text": "Hi"}),
        json!({"type": "wait"}),
    ];
    assert_eq!(sent(System::Windows, &[(Deed::Steps(steps.clone()), Some("mail"))]), [json!({"actions": steps})]);

    let stopped =
        |why: &str| json!({"ok": false, "error": why, "did": [{"by": "background"}], "look": true}).to_string();
    let why = "STOPPED after step 1 of 3: the owner has opened something else";
    let engine = FakeEngine::open(&[(409, &stopped(why)), (409, r#"{"error":"the owner is using the mouse"}"#)]);
    let (mut hands, news) = engine.hands(System::Mac);
    hands.act(1, &Deed::Steps(steps.clone()), None);
    let left = r#"[{"text":"Hi","type":"type"}, {"type":"wait"}]"#;
    let expected = format!("1 of 3 steps were done, then: {why} Not done: {left}");
    assert_eq!(news.outcome(), Outcome::Failed(expected));
    hands.act(2, &Deed::Steps(steps), None);
    assert!(matches!(news.outcome(), Outcome::Refused(_)));

    let long = json!({"type": "type", "text": "a".repeat(700)});
    engine.replies(&[(409, &stopped(why))]);
    hands.act(3, &Deed::Steps(vec![long.clone(), long]), None);
    assert_eq!(news.outcome(), Outcome::Failed(format!("1 of 2 steps were done, then: {why}")));
}

fn wait_until(is_so: impl Fn() -> bool) {
    let began = Instant::now();
    while !is_so() {
        assert!(began.elapsed() < Duration::from_secs(5), "it never happened");
        thread::sleep(ms(5));
    }
}

#[test]
fn the_app_in_front_is_woken_once_the_microphone_opens() {
    let engine = FakeEngine::open(&[(200, r#"{"ok":true}"#)]);
    let (mut hands, _news) = engine.hands(System::Mac);
    hands.stay_ready(true);
    wait_until(|| engine.asked().len() == 1);
    assert_eq!(engine.asked()[0].line, "POST /wake");
    hands.stay_ready(false);
    thread::sleep(ms(50));
    assert_eq!(engine.asked().len(), 1);
}

/// It looks into the folders of this computer, and opens nothing.
#[cfg(target_os = "macos")]
#[test]
fn tells_which_apps_there_are() {
    let (send, receive) = channel();
    let send = Mutex::new(send);
    let engine = FakeEngine::closed().engine(|| None);
    let mut hands =
        EngineHands::new(engine, News_::new().1, Arc::new(move |apps| drop(send.lock().unwrap().send(apps))));
    let mut told: Vec<String> = receive.recv_timeout(Duration::from_secs(10)).expect("the apps");
    told.sort();
    assert!(told.contains(&text("Safari")) && told == **hands.apps());
}

#[test]
fn waits_for_an_engine_that_is_just_starting() {
    let engine = FakeEngine::closed();
    engine.replies(&[(200, DID)]);
    let (mut hands, news) = engine.hands(System::Mac);
    hands.patience = Duration::from_secs(3);
    hands.act(1, &Deed::Scroll(3), None);
    thread::sleep(ms(80));
    engine.opener()();
    assert_eq!(news.outcome(), Outcome::Done);
}

/// The engine leaves out the rest once nobody listens.
#[test]
fn an_action_that_nobody_waits_for_is_given_up() {
    let engine = FakeEngine::open(&[(0, "")]);
    let (mut hands, news) = engine.hands(System::Mac);
    hands.act(1, &Deed::Scroll(3), None);
    wait_until(|| engine.asked().len() == 1);
    let began = Instant::now();
    hands.leave(1);
    assert!(matches!(news.outcome(), Outcome::Failed(_)));
    assert!(began.elapsed() < Duration::from_secs(2), "it would take 15 seconds");
}

fn screen(engine: &FakeEngine, start: impl Fn() + Send + Sync + 'static) -> (EngineScreen, News_) {
    let (news, tell) = News_::new();
    (EngineScreen::new(engine.engine(|| Some("t".into())), tell, start), news)
}

#[test]
fn an_engine_without_any_picture_is_blind_and_not_unchanged() {
    let denied = r#"{"capture_error":"the user declined."}"#;
    let engine = FakeEngine::open(&[(204, ""), (200, denied), (204, ""), (200, "{}")]);
    let (mut screen, news) = screen(&engine, || {});
    screen.look();
    assert_eq!(news.next(), News::Seen(Sight::Failed(text("I can't see the screen: the user declined."))));
    assert_eq!(engine.asked().last().unwrap().line, "GET /stats");
    screen.look();
    let yet = text("I can't see the screen yet. Try again in a moment.");
    assert_eq!(news.next(), News::Seen(Sight::Failed(yet)));
}

#[test]
fn the_screen_comes_from_the_engine_which_is_started_when_needed() {
    let engine = FakeEngine::closed();
    engine.replies(&[(200, "jpeg"), (204, ""), (403, r#"{"error":"eyeline is paused"}"#)]);
    let (starts, open) = (Arc::new(AtomicUsize::new(0)), engine.opener());
    let (counted, now) = (starts.clone(), starts.clone());
    let start = move || {
        counted.fetch_add(1, SeqCst);
        open();
    };
    let (news, tell) = News_::new();
    let token = move || Some(format!("t{}", now.load(SeqCst)));
    let mut screen = EngineScreen::new(engine.engine(token), tell, start);
    let last = || engine.asked().last().unwrap().clone();
    screen.look();
    assert_eq!(news.next(), News::Seen(Sight::Picture(text("anBlZw=="))));
    assert_eq!(starts.load(SeqCst), 1);
    assert!(last().headers.contains("Authorization: Bearer t1\r\n"), "a new engine has a new token");
    assert_eq!(last().line, "GET /frame?preset=claude&min_change=0.002");
    screen.look();
    assert_eq!(news.next(), News::Seen(Sight::Same));
    assert!(last().line.ends_with("&after=7"));
    screen.look();
    assert_eq!(news.next(), News::Seen(Sight::Failed(text("I can't see the screen: eyeline is paused."))));
    engine.replies(&[(200, "jpeg")]);
    screen.forget();
    screen.look();
    news.next();
    assert!(!last().line.contains("after"));
}

#[test]
fn two_questions_at_once_start_the_engine_once() {
    let engine = FakeEngine::closed();
    engine.replies(&[(200, "jpeg")]);
    let (starts, open) = (Arc::new(AtomicUsize::new(0)), engine.opener());
    let counted = starts.clone();
    let (mut screen, news) = screen(&engine, move || {
        thread::sleep(ms(30));
        counted.fetch_add(1, SeqCst);
        open();
    });
    screen.warm();
    screen.look();
    news.next();
    wait_until(|| engine.asked().len() == 2);
    assert_eq!(starts.load(SeqCst), 1);
    // The picture that only wakes it goes to no AI.
    assert_eq!(engine.asked().iter().filter(|asked| asked.line.ends_with("&unseen=1")).count(), 1);
}

/// Its picture belongs to a message that was held back, so the AI never gets it.
#[test]
fn what_is_forgotten_while_it_is_looked_up_stays_forgotten() {
    let engine = FakeEngine::closed();
    engine.replies(&[(200, "jpeg")]);
    let (mut screen, news) = screen(&engine, engine.opener());
    screen.look();
    screen.forget();
    news.next();
    screen.look();
    news.next();
    assert!(!engine.asked().last().unwrap().line.contains("after"));
}

#[test]
fn half_an_answer_is_none() {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = door.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = door.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]);
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nhalf").unwrap();
    });
    let engine = Engine::at(address.ip().to_string(), address.port(), || None);
    let (news, tell) = News_::new();
    EngineScreen::new(engine, tell, || {}).look();
    let told = "I can't see the screen: Eyeline does not answer.";
    assert_eq!(news.next(), News::Seen(Sight::Failed(told.into())));
}
