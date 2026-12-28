use super::*;
use crate::providers::sample;
use crate::state::{Face, Other, Question};
use parts::Saving;

const MS: fn(u64) -> Duration = Duration::from_millis;

/// The eye on a laptop, with a person who clicks and types, and a clock that only moves when it is told to.
struct Fixture {
    panel: Panel,
    state: State,
    now: Instant,
    /// Who clicks.
    by: By,
}

fn laptop() -> Screen {
    let (whole, area) = (Rect::new(0.0, 0.0, 1512.0, 982.0), Rect::new(0.0, 38.0, 1512.0, 874.0));
    Screen { whole, area, unit: 1.0, dots: 2.0 }
}

fn around() -> Surroundings {
    let (screens, taste) = (vec![laptop()], Taste::default());
    Surroundings { screens, taste, double: MS(500), high: Some(21.0), is_wayland: false }
}

fn kept() -> Kept {
    let mut kept = Kept::default();
    (kept.choices.provider, kept.asked_click) = (Some("claude".into()), true);
    kept
}

impl Fixture {
    fn new() -> Fixture {
        let mut fixture = Fixture::with(kept());
        fixture.set(|state| (state.mode, state.hears) = (Mode::Listening, true));
        fixture.wait(3000);
        fixture
    }

    fn with(kept: Kept) -> Fixture {
        let now = Instant::now();
        let mut panel = Panel::new(kept, around(), now);
        panel.hear(News::Providers(sample()), now);
        panel.wishes();
        Fixture { panel, state: State { mind: "Claude".into(), ..State::default() }, now, by: By::Person }
    }

    fn set(&mut self, set: impl FnOnce(&mut State)) {
        set(&mut self.state);
        self.panel.hear(News::State(self.state.clone()), self.now);
    }

    /// Wakes the panel whenever it wants to be woken.
    fn wait(&mut self, time: u64) {
        let end = self.now + MS(time);
        while let Some(next) = self.panel.next(self.now).filter(|&next| next <= end) {
            self.now = next.max(self.now + Duration::from_micros(1));
            self.panel.wake(self.now);
        }
        self.now = end;
        self.panel.wake(self.now);
    }

    fn scene(&mut self) -> Vec<Shown> {
        self.panel.scene(self.now)
    }

    fn pieces(&mut self) -> Vec<Piece> {
        self.scene().iter().map(|shown| shown.piece).collect()
    }

    fn find(&mut self, piece: Piece) -> Option<Shown> {
        self.scene().into_iter().find(|shown| shown.piece == piece)
    }

    /// Without the room for its shadow.
    fn frame(&mut self, piece: Piece) -> Rect {
        let shown = self.find(piece).expect("it is there");
        shown.rect.grown(-shown.view.margin())
    }

    fn acts(&mut self) -> Vec<Act> {
        let acts = self.panel.wishes().into_iter();
        acts.filter_map(|wish| if let Wish::Act(act) = wish { Some(act) } else { None }).collect()
    }

    /// Clicks in the middle of this spot, if it can be pressed.
    fn click(&mut self, piece: Piece, spot: Spot) {
        let Some(shown) = self.find(piece) else { panic!("{piece:?} is not there") };
        let Some((rect, _)) = shown.view.spots().into_iter().find(|(_, one)| *one == spot) else { return };
        let margin = shown.view.margin();
        self.click_at(piece, rect.moved(margin, margin).middle());
    }

    fn click_at(&mut self, piece: Piece, at: (f64, f64)) {
        let rect = self.find(piece).expect("it is there").rect;
        let pointer = (rect.x + at.0, rect.y + at.1);
        self.panel.moved(piece, at, pointer, self.now);
        self.panel.press(piece, at, pointer, self.by, self.now);
        self.panel.release(piece, at, self.now);
    }

    fn click_orb(&mut self) {
        self.click_at(Piece::Orb, (30.0, 30.0));
    }

    /// Opens the menu, goes to the entry with the pointer and clicks. `path`: "Model", "Opus 5.6".
    fn choose(&mut self, path: &[&str]) {
        self.panel.open_menu();
        for (depth, name) in path.iter().enumerate() {
            let piece = if depth == 0 { Piece::Menu } else { Piece::Submenu };
            let shown = self.find(piece).expect("a menu");
            let View::List(list) = &shown.view else { panic!("not a list") };
            let is_it = |row: &menu::Row| matches!(row, menu::Row::Does { name: one, .. } | menu::Row::Opens { name: one, .. } if one == name);
            let index = list.rows.iter().position(is_it).unwrap_or_else(|| panic!("no {name} in {:?}", list.rows));
            self.click(piece, Spot::One(index));
        }
        assert!(!self.panel.has_menu());
    }

    fn words(&mut self) -> String {
        menu::words(&self.panel.entries())
    }

    fn type_text(&mut self, text: &str) {
        self.choose(&["Type instead"]);
        self.panel.keys(Piece::Field, true);
        self.panel.write(Piece::Field, text);
    }

    fn key(&mut self, key: Key) {
        self.panel.key(Piece::Field, key, Held::default(), self.now);
    }
}

fn question(id: &str, text: &str) -> Option<Question> {
    Some(Question { id: id.into(), text: text.into() })
}

#[test]
fn only_the_orb_is_there_when_there_is_nothing_to_say() {
    let mut fixture = Fixture::with(kept());
    fixture.set(|state| (state.mode, state.hears) = (Mode::Listening, true));
    assert_eq!(fixture.pieces(), [Piece::Orb, Piece::Pill]);
    fixture.wait(2100);
    assert_eq!(fixture.pieces(), [Piece::Orb]);
    assert_eq!(fixture.scene()[0].rect, Rect::new(726.0, 38.0, 60.0, 60.0));
    assert_eq!(fixture.panel.next(fixture.now), None, "nothing happens until somebody does something");
}

#[test]
fn each_piece_is_as_large_as_what_it_shows() {
    let mut fixture = Fixture::new();
    fixture.set(|state| state.mode = Mode::Thinking);
    let short = fixture.frame(Piece::Pill);
    fixture.set(|state| state.doing = "Searching the web".into());
    let long = fixture.frame(Piece::Pill);
    assert!(short.height == 26.0 && long.height == 26.0);
    assert!(long.width > short.width + 20.0 && long.width < 200.0);
    let orb = fixture.frame(Piece::Orb);
    assert!((long.middle().0 - orb.middle().0).abs() <= 1.0);

    fixture.set(|state| {
        (state.question, state.mode, state.doing) = (question("7", "Delete it?"), Mode::Asking, String::new())
    });
    assert!(!fixture.pieces().contains(&Piece::Pill));
    assert!(fixture.frame(Piece::Card).height < 110.0);
    fixture.set(|state| state.question = question("8", &"A long command that goes on. ".repeat(90)));
    let height = fixture.frame(Piece::Card).height;
    assert!(height > 400.0 && height < 480.0, "{height}");
}

#[test]
fn a_long_question_can_be_read_to_its_end() {
    let mut fixture = Fixture::new();
    fixture.set(|state| {
        (state.question, state.mode) = (question("8", &"A long command that goes on. ".repeat(90)), Mode::Asking)
    });
    let scrolled = |fixture: &mut Fixture| match fixture.find(Piece::Card).map(|shown| shown.view) {
        Some(View::Card(card)) => (card.scrolled, card.room()),
        _ => panic!("no card"),
    };
    let (start, room) = scrolled(&mut fixture);
    assert!(start == 0.0 && room > 100.0);
    fixture.panel.wheel(Piece::Card, 1e6, fixture.now);
    assert_eq!(scrolled(&mut fixture), (room, room));
    fixture.set(|state| state.question = question("9", &"Another one. ".repeat(190)));
    assert_eq!(scrolled(&mut fixture).0, 0.0);
}

#[test]
fn nothing_covers_anything_else() {
    for place in [(734.0, 46.0), (10.0, 860.0), (1460.0, 500.0)] {
        let mut kept = kept();
        kept.choices.place = Some(place);
        let mut fixture = Fixture::with(kept);
        fixture.set(|state| (state.mode, state.hears) = (Mode::Listening, true));
        fixture.type_text("Hello");
        fixture.set(|state| (state.mode, state.reply) = (Mode::Speaking, "This is a map of Rome. ".into()));
        let pieces = fixture.pieces();
        assert_eq!(pieces, [Piece::Orb, Piece::Pill, Piece::Field, Piece::Caption]);
        let frames: Vec<Rect> = pieces.into_iter().map(|piece| fixture.frame(piece)).collect();
        for (at, frame) in frames.iter().enumerate() {
            assert!(frames[at + 1..].iter().all(|other| other.shares(frame) == 0.0), "{frames:?}");
            assert_eq!(laptop().room().shares(frame), frame.width * frame.height, "{frame:?} is cut off");
        }
    }
}

#[test]
fn every_button_works() {
    let mut fixture = Fixture::new();
    fixture.set(|state| (state.mode, state.reply) = (Mode::Speaking, "This is a map. ".into()));
    assert!(fixture.pieces().contains(&Piece::Caption));
    fixture.click(Piece::Pill, Spot::Stop);
    assert_eq!(fixture.acts(), [Act::Stop]);
    assert!(!fixture.pieces().contains(&Piece::Caption));

    fixture.set(|state| (state.question, state.mode) = (question("7", "Delete it?"), Mode::Asking));
    fixture.wait(700);
    fixture.click(Piece::Card, Spot::Weak);
    fixture.click(Piece::Card, Spot::Strong);
    let answer = |allow| Act::Answer { id: "7".into(), allow };
    assert_eq!(fixture.acts(), [answer(false), answer(true)]);

    fixture.set(|state| (state.question, state.problem) = (None, Some("No connection".into())));
    fixture.click(Piece::Card, Spot::Strong);
    assert_eq!(fixture.acts(), [Act::Retry]);
}

#[test]
fn a_click_signs_in_or_takes_the_other_ai() {
    let mut fixture = Fixture::new();
    let card = |fixture: &mut Fixture| match fixture.find(Piece::Card).map(|shown| shown.view) {
        Some(View::Card(card)) => (card.weak, card.strong),
        _ => panic!("no card"),
    };
    let named = |name: &str| Some(name.to_string());
    fixture.set(|state| {
        (state.mind, state.problem) = ("Claude".into(), Some("You are signed out of Claude.".into()));
        state.sign_in = SignIn::Needed;
    });
    assert_eq!(card(&mut fixture), (None, named("Sign in to Claude")));
    let sign_in = |fixture: &mut Fixture| {
        let shown = fixture.find(Piece::Card).expect("a card");
        shown.view.spots().into_iter().find(|(_, spot)| *spot == Spot::Strong).map(|(rect, _)| rect)
    };
    let place = sign_in(&mut fixture);
    assert!(!fixture.pieces().contains(&Piece::Pill));
    fixture.click(Piece::Card, Spot::Strong);
    assert_eq!(fixture.acts(), [Act::SignIn]);

    // The other one comes a moment later.
    fixture.panel.kept.choices.models.insert("codex".into(), "gpt-6.2-sol".into());
    fixture.set(|state| state.other = Some(Other { id: "codex".into(), name: "ChatGPT".into() }.into()));
    assert_eq!(card(&mut fixture), (named("Use ChatGPT instead"), named("Sign in to Claude")));
    fixture.click(Piece::Card, Spot::Weak);
    assert_eq!(fixture.acts(), []);
    fixture.wait(700);
    assert_eq!(sign_in(&mut fixture), place, "it does not move away under their hand");
    fixture.click(Piece::Card, Spot::Strong);
    fixture.click(Piece::Card, Spot::Weak);
    let used = Act::Use { provider: "codex".into(), model: "gpt-6.2-sol".into() };
    assert_eq!(fixture.acts(), [Act::SignIn, used]);
    assert_eq!(fixture.panel.kept.choices.provider.as_deref(), Some("codex"));

    // Whoever clicks twice on "Sign in" does not cancel it with that.
    let approve = "Approve it on the page in your browser. Then I go on by myself.";
    fixture.set(|state| (state.sign_in, state.problem) = (SignIn::Waiting, Some(approve.into())));
    assert_eq!(card(&mut fixture), (named("Cancel"), None));
    fixture.click(Piece::Card, Spot::Weak);
    assert_eq!(fixture.acts(), []);
    fixture.wait(700);
    fixture.click(Piece::Card, Spot::Weak);
    assert_eq!(fixture.acts(), [Act::CancelSignIn]);
}

#[test]
fn a_question_that_has_just_appeared_cannot_be_answered() {
    let mut fixture = Fixture::new();
    fixture.set(|state| (state.question, state.mode) = (question("7", "Delete it?"), Mode::Asking));
    fixture.click(Piece::Card, Spot::Strong);
    fixture.wait(600);
    fixture.click(Piece::Card, Spot::Strong);
    assert_eq!(fixture.acts(), []);
    fixture.wait(100);
    fixture.click(Piece::Card, Spot::Strong);
    assert_eq!(fixture.acts(), [Act::Answer { id: "7".into(), allow: true }]);
    // The next one is new again, also when the pointer still lies there.
    fixture.set(|state| state.question = question("8", "Delete all of it?"));
    fixture.click(Piece::Card, Spot::Strong);
    assert_eq!(fixture.acts(), []);
}

#[test]
fn a_press_that_began_on_the_last_question_does_not_answer_the_next() {
    let mut fixture = Fixture::new();
    fixture.set(|state| (state.question, state.mode) = (question("7", "Delete it?"), Mode::Asking));
    fixture.wait(700);
    let shown = fixture.find(Piece::Card).expect("a card");
    let (rect, _) = shown.view.spots().into_iter().find(|(_, spot)| *spot == Spot::Strong).expect("a button");
    let at = rect.moved(MARGIN, MARGIN).middle();
    fixture.panel.press(Piece::Card, at, at, By::Person, fixture.now);
    fixture.set(|state| state.question = question("8", "Wipe it?"));
    fixture.wait(800);
    fixture.panel.release(Piece::Card, at, fixture.now);
    assert_eq!(fixture.acts(), []);
}

#[test]
fn a_button_that_is_left_while_it_is_pressed_does_nothing() {
    let mut fixture = Fixture::new();
    fixture.set(|state| state.mode = Mode::Thinking);
    let shown = fixture.find(Piece::Pill).expect("a pill");
    let at = shown.view.spots()[0].0.moved(MARGIN, MARGIN).middle();
    fixture.panel.press(Piece::Pill, at, at, By::Person, fixture.now);
    fixture.panel.moved(Piece::Pill, (0.0, 0.0), at, fixture.now);
    fixture.panel.release(Piece::Pill, (0.0, 0.0), fixture.now);
    assert_eq!(fixture.acts(), []);
}

#[test]
fn the_rest_is_in_the_menu() {
    let mut fixture = Fixture::new();
    let names = fixture.words();
    let first: Vec<&str> = names.lines().map(str::trim).collect();
    assert_eq!(first[..4], ["Mute", "Only when I say its name", "Type instead", "----"]);
    for line in
        ["AI >  Claude", "Model >  Sonnet 5.6", "Voice >  Miles", "[x] Captions", "Work without asking", "Quit Eyeline"]
    {
        assert!(first.contains(&line), "no {line} in\n{names}");
    }
    fixture.choose(&["Mute"]);
    fixture.choose(&["Quit Eyeline"]);
    assert_eq!(fixture.acts(), [Act::ToggleMicrophone, Act::Quit]);

    fixture.set(|state| state.reply = "This is a map. ".into());
    fixture.wait(5000);
    assert_eq!(fixture.pieces(), [Piece::Orb]);
    fixture.choose(&["Show the last answer"]);
    assert_eq!(fixture.pieces(), [Piece::Orb, Piece::Card]);
    fixture.click(Piece::Card, Spot::Weak);
    assert_eq!(fixture.pieces(), [Piece::Orb]);
    // What the person says next closes it too.
    fixture.choose(&["Show the last answer"]);
    fixture.set(|state| state.heard = "And now".into());
    assert!(!fixture.pieces().contains(&Piece::Card));
}

#[test]
fn a_click_on_the_tasks_shows_what_they_are_and_stops_one_of_them() {
    let task = |id: &str, name: &str| Task { id: id.into(), name: name.into() };
    let (kim, film) =
        (task("kim", "Write to Kim"), task("k7", "Waiting until Studio says “Render complete”, however long it takes"));
    let mut fixture = Fixture::new();
    fixture.set(|state| state.tasks = vec![kim.clone(), film.clone()]);
    fixture.click(Piece::Pill, Spot::Tasks);
    let small = fixture.frame(Piece::Card);
    let Some(View::Card(card)) = fixture.find(Piece::Card).map(|shown| shown.view) else { panic!("no card") };
    assert_eq!(card.list, [kim.name.clone(), film.name.clone()]);
    fixture.click(Piece::Card, Spot::One(1));
    assert_eq!(fixture.acts(), [Act::StopTask("k7".into())]);

    // Another one has begun: the lines have moved, so a click could mean the wrong one.
    fixture.set(|state| state.tasks = vec![film.clone(), kim.clone(), task("b", "Look it up")]);
    assert!(fixture.frame(Piece::Card).height > small.height);
    fixture.click(Piece::Card, Spot::One(0));
    assert_eq!(fixture.acts(), []);
    fixture.wait(700);
    fixture.click(Piece::Card, Spot::One(0));
    assert_eq!(fixture.acts(), [Act::StopTask("k7".into())]);

    fixture.set(|state| (state.question, state.mode) = (question("7", "Delete it?"), Mode::Asking));
    let Some(View::Card(card)) = fixture.find(Piece::Card).map(|shown| shown.view) else { panic!("no card") };
    assert_eq!((card.text.as_str(), card.list.len()), ("Delete it?", 0), "a question comes first");
    fixture.set(|state| (state.question, state.mode) = (None, Mode::Listening));
    fixture.wait(700);
    fixture.click(Piece::Card, Spot::Weak);
    assert_eq!(fixture.pieces(), [Piece::Orb, Piece::Pill]);
    fixture.choose(&["Show the tasks"]);
    assert!(fixture.pieces().contains(&Piece::Card));
    // It goes by itself when all are over, and does not come back with the next one.
    fixture.set(|state| state.tasks.clear());
    assert_eq!(fixture.pieces(), [Piece::Orb]);
    fixture.set(|state| state.tasks = vec![kim.clone()]);
    assert_eq!(fixture.pieces(), [Piece::Orb, Piece::Pill]);
}

#[test]
fn it_can_be_told_to_wait_for_its_name() {
    let mut fixture = Fixture::new();
    assert_eq!(fixture.pieces(), [Piece::Orb]);
    fixture.choose(&["Only when I say its name"]);
    assert_eq!(fixture.acts(), [Act::Aside(true)]);
    fixture.set(|state| state.is_aside = true);
    assert!(fixture.words().contains("[x] Only when I say its name"));
    let pill = |fixture: &mut Fixture| match fixture.find(Piece::Pill).map(|shown| shown.view) {
        Some(View::Pill(pill)) => Some(pill.status.text),
        _ => None,
    };
    assert_eq!(pill(&mut fixture).as_deref(), Some("Say “Eyeline”"));
    fixture.wait(3000);
    assert_eq!(pill(&mut fixture), None);
    fixture.choose(&["Only when I say its name"]);
    assert_eq!(fixture.acts(), [Act::Aside(false)]);
    fixture.set(|state| state.is_aside = false);
    assert_eq!(pill(&mut fixture).as_deref(), Some("Listening"));
    // A call does the same, and the switch in the menu ends that too.
    fixture.wait(3000);
    fixture.set(|state| (state.is_aside, state.is_in_call) = (true, true));
    assert_eq!(pill(&mut fixture).as_deref(), Some("In a call: say “Eyeline”"));
    fixture.choose(&["Only when I say its name"]);
    assert_eq!(fixture.acts(), [Act::Aside(false)]);
    fixture.set(|state| (state.is_aside, state.is_in_call) = (false, false));
    // Whoever is muted has nothing to choose there.
    fixture.set(|state| (state.mode, state.hears) = (Mode::Muted, false));
    assert!(!fixture.words().contains("its name"));
}

#[test]
fn what_it_has_learnt_can_be_forgotten_once_there_is_something() {
    let mut fixture = Fixture::new();
    assert!(!fixture.words().contains("Forget"));
    fixture.set(|state| state.has_learnt = true);
    fixture.choose(&["Forget what you have learnt"]);
    assert_eq!(fixture.acts(), [Act::ForgetHabits]);
}

#[test]
fn only_my_voice_is_there_once_it_is_known() {
    let mut fixture = Fixture::new();
    assert!(!fixture.words().contains("my voice"));
    fixture.set(|state| state.knows_owner = true);
    assert!(fixture.words().contains("[x] Only my voice"));
    fixture.choose(&["Only my voice"]);
    assert!(fixture.panel.kept.choices.hears_anybody);
    assert_eq!(fixture.panel.wishes(), [Wish::Save(fixture.panel.kept.clone()), Wish::Act(Act::HearsAnybody(true))]);
    assert!(!fixture.words().contains("[x] Only my voice"));
    fixture.choose(&["Only my voice"]);
    assert_eq!(fixture.acts(), [Act::HearsAnybody(false)]);
}

#[test]
fn when_to_save_usage_is_the_choice_of_the_person_and_is_kept() {
    let mut fixture = Fixture::new();
    fixture.set(|state| (state.usage, state.saving) = (vec!["Today: 3 orders".into()], Some(Saving::Automatic)));
    fixture.choose(&["Usage", "Never save usage"]);
    assert_eq!(fixture.panel.wishes(), [Wish::Save(fixture.panel.kept.clone()), Wish::Act(Act::Save(Saving::Never))]);
    fixture.set(|state| state.saving = Some(Saving::Never));
    fixture.choose(&["Usage", "Never save usage"]);
    assert_eq!(fixture.panel.kept.choices.saving, Saving::Never, "a second click does not switch it back");
}

#[test]
fn ai_model_and_voice_can_be_chosen() {
    let mut fixture = Fixture::new();
    fixture.choose(&["Model", "Opus 5.6"]);
    let uses = |provider: &str, model: &str| Act::Use { provider: provider.into(), model: model.into() };
    assert_eq!(fixture.acts(), [uses("claude", "claude-opus-5-6")]);
    // The one that is on stays as it is.
    fixture.choose(&["Model", "Opus 5.6"]);
    assert_eq!(fixture.acts(), []);
    fixture.choose(&["AI", "ChatGPT"]);
    assert_eq!(fixture.acts(), [uses("codex", "gpt-6.1-terra")]);
    // Each has the model that was chosen for it.
    fixture.choose(&["AI", "Claude"]);
    assert_eq!(fixture.acts(), [uses("claude", "claude-opus-5-6")]);
    fixture.choose(&["Voice", "Zoey"]);
    assert_eq!(fixture.panel.wishes(), [Wish::Save(fixture.panel.kept.clone()), Wish::Act(Act::Speak("zoey".into()))]);
    let words = fixture.words();
    assert!(words.contains("[x] Opus 5.6") && words.contains("[x] Zoey") && words.contains("[x] Claude"), "{words}");
    // Only what is on this computer is in the menu. The rest is one step away.
    assert!(!words.contains("OpenCode"));
    fixture.choose(&["AI", "More..."]);
    assert!(fixture.pieces().contains(&Piece::Start));
}

#[test]
fn the_way_to_the_menu_beside_it_may_cross_other_entries() {
    let mut fixture = Fixture::new();
    fixture.panel.open_menu();
    let list = fixture.find(Piece::Menu).expect("a menu");
    let rows: Vec<(f64, f64)> =
        list.view.spots().into_iter().map(|(rect, _)| rect.moved(MARGIN, MARGIN).middle()).collect();
    let open = |fixture: &mut Fixture| match fixture.find(Piece::Submenu).map(|shown| shown.view) {
        Some(View::List(list)) => list.rows.len(),
        _ => 0,
    };
    // AI, Model and Voice are the fourth to the sixth.
    fixture.panel.moved(Piece::Menu, rows[3], (0.0, 0.0), fixture.now);
    let ais = open(&mut fixture);
    assert_eq!(ais, 4);
    fixture.panel.moved(Piece::Menu, rows[4], (0.0, 0.0), fixture.now);
    fixture.wait(100);
    fixture.panel.moved(Piece::Submenu, (40.0, 40.0), (0.0, 0.0), fixture.now);
    fixture.wait(1000);
    assert_eq!(open(&mut fixture), ais);
    // Whoever stays there means it.
    fixture.panel.moved(Piece::Menu, rows[5], (0.0, 0.0), fixture.now);
    fixture.wait(300);
    assert_eq!(open(&mut fixture), menu::VOICES.len());
    fixture.panel.moved(Piece::Menu, rows[0], (0.0, 0.0), fixture.now);
    fixture.wait(300);
    assert_eq!(open(&mut fixture), 0);
}

#[test]
fn the_menu_can_be_used_with_the_keys() {
    let mut fixture = Fixture::new();
    fixture.panel.open_menu();
    let down = [Key::Down; 5];
    for key in down.into_iter().chain([Key::Right, Key::Down, Key::Enter]) {
        fixture.panel.key(Piece::Orb, key, Held::default(), fixture.now);
    }
    assert_eq!(fixture.acts(), [Act::Use { provider: "claude".into(), model: "claude-opus-5-6".into() }]);
    fixture.panel.open_menu();
    fixture.panel.menu_key(Key::Escape, fixture.now);
    assert!(!fixture.panel.has_menu());
}

/// Nobody has spoken since the week was over, and the eye only hears of that when the menu is opened.
#[test]
fn how_full_the_week_is_changes_in_the_open_menu() {
    let mut fixture = Fixture::new();
    fixture.set(|state| (state.week, state.usage) = ("95 % this week".into(), vec!["This week: 95 % used".into()]));
    fixture.panel.open_menu();
    let rows = |fixture: &mut Fixture, piece| match fixture.find(piece).map(|shown| shown.view) {
        Some(View::List(list)) => list.rows,
        _ => panic!("no menu"),
    };
    let usage = |now: &str| menu::Row::Opens { name: "Usage".into(), now: now.into() };
    let index =
        rows(&mut fixture, Piece::Menu).iter().position(|row| *row == usage("95 % this week")).expect("it is there");
    fixture.click(Piece::Menu, Spot::One(index));
    assert!(rows(&mut fixture, Piece::Submenu).contains(&menu::Row::Reads("This week: 95 % used".into())));
    fixture.set(|state| {
        (state.week, state.usage) = (String::new(), vec!["Claude has not told how full your plan is".into()])
    });
    assert_eq!(rows(&mut fixture, Piece::Menu)[index], usage(""));
    assert!(
        rows(&mut fixture, Piece::Submenu)
            .contains(&menu::Row::Reads("Claude has not told how full your plan is".into()))
    );
}

#[test]
fn menus_are_seen_whole_wherever_the_eye_is() {
    for place in [(0.0, 45.0), (1460.0, 60.0), (1468.0, 860.0), (700.0, 860.0), (700.0, 500.0)] {
        let mut kept = kept();
        kept.choices.place = Some(place);
        let mut fixture = Fixture::with(kept);
        // With all that there can be in it.
        fixture.set(|state| (state.mode, state.hears, state.knows_owner) = (Mode::Listening, true, true));
        fixture.panel.open_menu();
        let menu = fixture.find(Piece::Menu).expect("a menu");
        let voice = menu.view.spots()[6].0.moved(MARGIN, MARGIN).middle();
        fixture.panel.moved(Piece::Menu, voice, (0.0, 0.0), fixture.now);
        for piece in [Piece::Menu, Piece::Submenu] {
            let frame = fixture.frame(piece);
            assert_eq!(laptop().room().shares(&frame), frame.width * frame.height, "{piece:?} at {place:?}");
        }
    }
}

#[test]
fn captions_can_be_switched_off() {
    let mut fixture = Fixture::new();
    fixture.choose(&["Captions"]);
    fixture.set(|state| (state.mode, state.reply) = (Mode::Speaking, "This is a map. ".into()));
    assert!(!fixture.pieces().contains(&Piece::Caption));
    assert!(!fixture.panel.kept.captions);
    fixture.choose(&["Captions"]);
    assert!(fixture.pieces().contains(&Piece::Caption));
}

#[test]
fn a_click_mutes_at_once_and_unmutes_after_a_moment() {
    let mut fixture = Fixture::new();
    fixture.click_orb();
    assert_eq!(fixture.acts(), [Act::ToggleMicrophone]);
    fixture.set(|state| (state.mode, state.hears) = (Mode::Muted, false));
    fixture.wait(1000);
    fixture.click_orb();
    assert_eq!(fixture.acts(), []);
    fixture.wait(500);
    assert_eq!(fixture.acts(), [Act::ToggleMicrophone]);
}

#[test]
fn whoever_is_muted_stays_muted_when_they_want_to_type() {
    let mut fixture = Fixture::new();
    fixture.set(|state| (state.mode, state.hears) = (Mode::Muted, false));
    fixture.wait(3000);
    fixture.click_orb();
    fixture.wait(200);
    fixture.click_orb();
    assert_eq!(fixture.panel.wishes(), [Wish::Keys(Piece::Field)]);
    fixture.wait(1000);
    assert_eq!(fixture.acts(), []);
    assert_eq!(fixture.pieces(), [Piece::Orb, Piece::Field]);
}

#[test]
fn whoever_is_heard_is_still_heard_after_two_clicks() {
    let mut fixture = Fixture::new();
    fixture.click_orb();
    fixture.set(|state| (state.mode, state.hears) = (Mode::Muted, false));
    fixture.wait(200);
    fixture.click_orb();
    assert_eq!(fixture.acts(), [Act::ToggleMicrophone, Act::ToggleMicrophone]);
    assert!(fixture.pieces().contains(&Piece::Field));
}

#[test]
fn it_can_be_dragged_and_remembers_its_place() {
    let mut fixture = Fixture::new();
    let start = fixture.frame(Piece::Orb);
    let at = (30.0, 30.0);
    fixture.panel.press(Piece::Orb, at, (756.0, 68.0), By::Person, fixture.now);
    fixture.panel.moved(Piece::Orb, at, (757.0, 69.0), fixture.now);
    assert_eq!(fixture.frame(Piece::Orb), start, "a hand that only clicks is not still either");
    fixture.panel.moved(Piece::Orb, at, (856.0, 268.0), fixture.now);
    fixture.panel.release(Piece::Orb, at, fixture.now);
    assert_eq!(fixture.frame(Piece::Orb), start.moved(100.0, 200.0));
    let kept = fixture.panel.kept.clone();
    assert_eq!(fixture.panel.wishes(), [Wish::Save(kept.clone())]);

    let mut next = Fixture::with(kept);
    assert_eq!(next.frame(Piece::Orb), start.moved(100.0, 200.0));
    next.choose(&["Move to the top centre"]);
    assert_eq!(next.frame(Piece::Orb), start);
    let mut third = Fixture::with(next.panel.kept.clone());
    assert_eq!(third.frame(Piece::Orb), start);
}

#[test]
fn it_comes_back_when_its_screen_is_unplugged() {
    let whole = Rect::new(1512.0, 0.0, 2560.0, 1440.0);
    let second = Screen { whole, area: whole, unit: 1.0, dots: 1.0 };
    let mut kept = kept();
    (kept.choices.place, kept.screen) = (Some((900.0, 700.0)), Some((1512.0, 0.0)));
    let both = Surroundings { screens: vec![laptop(), second], ..around() };
    let now = Instant::now();
    let mut panel = Panel::new(kept, both, now);
    assert_eq!(panel.scene(now)[0].screen, second);
    panel.surround(around());
    let shown = panel.scene(now).remove(0);
    assert_eq!((shown.screen, shown.rect), (laptop(), Rect::new(726.0, 38.0, 60.0, 60.0)));
}

#[test]
fn only_the_round_part_takes_clicks() {
    let mut fixture = Fixture::new();
    fixture.click_at(Piece::Orb, (11.0, 11.0));
    assert_eq!(fixture.acts(), []);
    fixture.click_at(Piece::Orb, (9.0, 30.0));
    assert_eq!(fixture.acts(), [Act::ToggleMicrophone]);
}

#[test]
fn the_field_closes_on_escape_and_sends_on_enter() {
    let mut fixture = Fixture::new();
    fixture.type_text("What is this?");
    fixture.key(Key::Escape);
    assert_eq!(fixture.acts(), []);
    assert_eq!(fixture.pieces(), [Piece::Orb]);
    // What has been written is still there.
    fixture.type_text(" Really?");
    fixture.key(Key::Enter);
    assert_eq!(fixture.acts(), [Act::Send("What is this? Really?".into())]);
    assert_eq!(fixture.pieces(), [Piece::Orb]);
    fixture.type_text("  ");
    fixture.key(Key::Enter);
    assert_eq!(fixture.acts(), []);
}

#[test]
fn a_draft_does_not_take_the_keyboard_back() {
    let mut fixture = Fixture::new();
    let asks =
        |fixture: &mut Fixture| fixture.panel.wishes().iter().filter(|wish| **wish == Wish::Keys(Piece::Field)).count();
    fixture.type_text("What is");
    assert_eq!(asks(&mut fixture), 1);
    // The person goes on in another app, and the AI does this and that.
    fixture.panel.keys(Piece::Field, false);
    for doing in ["Clicking", "Typing", ""] {
        fixture.set(|state| state.doing = doing.into());
        assert!(fixture.pieces().contains(&Piece::Field));
    }
    assert_eq!(asks(&mut fixture), 0);
    fixture.choose(&["Type instead"]);
    assert_eq!(asks(&mut fixture), 1);
}

#[test]
fn an_empty_field_goes_with_the_keyboard() {
    let mut fixture = Fixture::new();
    fixture.type_text("");
    fixture.panel.keys(Piece::Field, false);
    assert_eq!(fixture.pieces(), [Piece::Orb]);
}

#[test]
fn escape_twice_stops() {
    let mut fixture = Fixture::new();
    fixture.set(|state| state.mode = Mode::Thinking);
    fixture.type_text("");
    fixture.key(Key::Escape);
    assert_eq!(fixture.acts(), []);
    fixture.key(Key::Escape);
    assert_eq!(fixture.acts(), [Act::Stop]);
    assert!(!fixture.pieces().contains(&Piece::Field));
    // One alone only closes it.
    fixture.type_text("");
    fixture.key(Key::Escape);
    fixture.wait(1100);
    assert!(!fixture.pieces().contains(&Piece::Field));
    assert_eq!(fixture.acts(), []);
}

#[test]
fn copying_and_pasting_goes_through_the_clipboard() {
    let mut fixture = Fixture::new();
    fixture.type_text("What is this?");
    fixture.panel.wishes();
    fixture.key(Key::SelectAll);
    fixture.key(Key::Copy);
    fixture.key(Key::Paste);
    assert_eq!(fixture.panel.wishes(), [Wish::Copy("What is this?".into()), Wish::Paste(Piece::Field)]);
}

#[test]
fn working_without_asking_is_explained_once() {
    let mut fixture = Fixture::new();
    fixture.choose(&["Work without asking"]);
    // A click right now was meant for what was there before.
    fixture.click(Piece::Card, Spot::Strong);
    assert_eq!(fixture.acts(), []);
    fixture.wait(700);
    fixture.click(Piece::Card, Spot::Weak);
    assert_eq!(fixture.acts(), []);
    assert_eq!(fixture.pieces(), [Piece::Orb]);
    fixture.choose(&["Work without asking"]);
    fixture.wait(700);
    fixture.click(Piece::Card, Spot::Strong);
    assert_eq!(fixture.acts(), [Act::WorksAlone(true)]);
    fixture.set(|state| state.works_alone = true);
    assert!(!fixture.pieces().contains(&Piece::Card));
    assert!(matches!(&fixture.scene()[0].view, View::Orb(sight) if sight.orb.is_alone));
    assert!(fixture.words().contains("[x] Work without asking"));
    assert!(fixture.panel.kept.choices.works_alone);

    // Off with one click, and on again with one click, now that the person knows it.
    fixture.choose(&["Work without asking"]);
    fixture.set(|state| state.works_alone = false);
    fixture.choose(&["Work without asking"]);
    assert_eq!(fixture.acts(), [Act::WorksAlone(false), Act::WorksAlone(true)]);
}

#[test]
fn nothing_is_asked_while_it_works_without_asking() {
    let mut fixture = Fixture::new();
    fixture.set(|state| {
        (state.works_alone, state.question, state.mode) = (true, question("7", "Delete it?"), Mode::Asking)
    });
    assert!(!fixture.pieces().contains(&Piece::Card));
    assert!(matches!(&fixture.scene()[0].view, View::Orb(sight) if sight.orb.face == Face::Works));
    // What it cannot do is still said.
    fixture.set(|state| (state.question, state.problem) = (None, Some("No connection".into())));
    assert!(
        matches!(fixture.find(Piece::Card).map(|shown| shown.view), Some(View::Card(card)) if card.text == "No connection")
    );
}

#[test]
fn the_first_start_asks_which_ai_and_nothing_else() {
    let mut fixture = Fixture::with(Kept::default());
    assert_eq!(fixture.pieces(), [Piece::Start]);
    fixture.click(Piece::Start, Spot::One(0));
    fixture.click(Piece::Start, Spot::Go);
    let used = Act::Use { provider: "claude".into(), model: "claude-sonnet-5-6".into() };
    let kept = fixture.panel.kept.clone();
    assert_eq!(kept.choices.provider.as_deref(), Some("claude"));
    assert_eq!(fixture.panel.wishes(), [Wish::Save(kept), Wish::Act(used)]);
    assert_eq!(fixture.pieces(), [Piece::Orb, Piece::Pill]);
}

#[test]
fn the_first_window_waits_a_moment_for_the_list() {
    let now = Instant::now();
    let mut panel = Panel::new(Kept::default(), around(), now);
    assert_eq!(panel.scene(now), []);
    let later = panel.next(now).expect("it does not wait for ever");
    panel.wake(later);
    let height = panel.scene(later)[0].rect.height;
    panel.hear(News::Providers(sample()), later);
    assert!(panel.scene(later)[0].rect.height > height);
}

/// The person has chosen an AI, and there is an engine that may not click yet.
fn asked() -> Fixture {
    let mut fixture = Fixture::with(Kept::default());
    fixture.set(|state| state.may_click = Some(false));
    fixture.click(Piece::Start, Spot::One(0));
    fixture.click(Piece::Start, Spot::Go);
    assert!(asks_click(&mut fixture));
    fixture.panel.wishes();
    fixture
}

fn asks_click(fixture: &mut Fixture) -> bool {
    matches!(fixture.find(Piece::Start).map(|shown| shown.view), Some(View::Start(start)) if start.asks_click())
}

#[test]
fn after_the_model_it_asks_whether_it_may_click() {
    let mut fixture = asked();
    // A click right now was meant for the page before.
    fixture.click(Piece::Start, Spot::Strong);
    assert_eq!(fixture.acts(), []);
    fixture.wait(700);
    fixture.click(Piece::Start, Spot::Strong);
    assert_eq!(fixture.acts(), [Act::MayClick(true)]);
    assert!(!fixture.pieces().contains(&Piece::Start));
    // It is asked only once, also when nothing has come of it.
    fixture.set(|state| state.level = 0.1);
    assert!(!fixture.pieces().contains(&Piece::Start));
    let mut next = Fixture::with(fixture.panel.kept.clone());
    next.set(|state| state.may_click = Some(false));
    assert!(!next.pieces().contains(&Piece::Start));
}

#[test]
fn not_now_switches_nothing_on() {
    let mut fixture = asked();
    fixture.wait(700);
    fixture.click(Piece::Start, Spot::Weak);
    assert_eq!(fixture.panel.wishes(), [Wish::Save(fixture.panel.kept.clone())]);
    assert!(!fixture.pieces().contains(&Piece::Start) && fixture.panel.kept.asked_click);
    // Closing the window means the same.
    let mut fixture = asked();
    fixture.panel.close_start();
    assert_eq!((fixture.acts(), fixture.panel.kept.asked_click), (vec![], true));
}

#[test]
fn it_waits_for_the_engine_before_it_asks_whether_it_may_click() {
    let mut fixture = Fixture::with(Kept::default());
    fixture.click(Piece::Start, Spot::One(0));
    fixture.click(Piece::Start, Spot::Go);
    assert!(!fixture.pieces().contains(&Piece::Start) && !fixture.panel.kept.asked_click);
    fixture.set(|state| state.may_click = Some(false));
    assert!(asks_click(&mut fixture));
    // It goes with the engine, and it is not asked where it is allowed already.
    fixture.set(|state| state.may_click = None);
    assert!(!fixture.pieces().contains(&Piece::Start) && !fixture.panel.kept.asked_click);
    fixture.set(|state| state.may_click = Some(true));
    assert!(!fixture.pieces().contains(&Piece::Start));
}

#[test]
fn whether_it_may_click_can_be_changed_in_the_menu() {
    let mut fixture = Fixture::new();
    assert!(fixture.words().contains("May click and type (grey)"));
    fixture.set(|state| state.may_click = Some(false));
    fixture.choose(&["May click and type"]);
    assert_eq!(fixture.acts(), [Act::MayClick(true)]);
    // The tick tells what the engine says, and not what somebody has wished.
    assert!(!fixture.words().contains("[x] May click"));
    fixture.set(|state| state.may_click = Some(true));
    assert!(fixture.words().contains("[x] May click and type"));
    fixture.choose(&["May click and type"]);
    assert_eq!(fixture.acts(), [Act::MayClick(false)]);
}

#[test]
fn the_engine_cannot_let_itself_click_or_answer_for_the_person() {
    let mut fixture = asked();
    fixture.wait(700);
    fixture.by = By::Engine;
    fixture.click(Piece::Start, Spot::Strong);
    assert_eq!(fixture.acts(), []);
    assert!(asks_click(&mut fixture));

    let mut fixture = Fixture::new();
    fixture.set(|state| {
        (state.may_click, state.question, state.mode) = (Some(false), question("7", "Delete it?"), Mode::Asking)
    });
    fixture.wait(700);
    fixture.by = By::Engine;
    fixture.panel.open_menu();
    let shown = fixture.find(Piece::Menu).expect("a menu");
    for (rect, _) in shown.view.spots() {
        fixture.click_at(Piece::Menu, rect.moved(MARGIN, MARGIN).middle());
    }
    fixture.panel.close_menu();
    fixture.click(Piece::Card, Spot::Strong);
    fixture.click_orb();
    assert_eq!(fixture.acts(), []);
}

#[test]
fn a_key_brings_only_the_question_whether_it_may_click() {
    let mut fixture = Fixture::new();
    let enter = |fixture: &mut Fixture| {
        fixture.panel.open_menu();
        let list = fixture.panel.menu.as_ref().map(|menu| menu.list.rows.clone()).unwrap_or_default();
        let is_it = |row: &menu::Row| matches!(row, menu::Row::Does { name, .. } if name == "May click and type");
        let index = list.iter().position(is_it);
        while fixture.panel.menu.as_ref().is_some_and(|menu| menu.list.over != index) {
            fixture.panel.menu_key(Key::Down, fixture.now);
        }
        fixture.panel.menu_key(Key::Enter, fixture.now);
    };
    fixture.set(|state| state.may_click = Some(false));
    enter(&mut fixture);
    fixture.wait(1000);
    for key in [Key::Enter, Key::Tab, Key::Enter] {
        fixture.panel.key(Piece::Start, key, Held::default(), fixture.now);
    }
    assert_eq!(fixture.acts(), []);
    assert!(asks_click(&mut fixture));
    fixture.panel.key(Piece::Start, Key::Escape, Held::default(), fixture.now);
    assert!(!asks_click(&mut fixture));
    // Off it goes also by a key.
    fixture.set(|state| state.may_click = Some(true));
    enter(&mut fixture);
    assert_eq!(fixture.acts(), [Act::MayClick(false)]);
}

#[test]
fn started_again_it_hops_and_says_how_it_is() {
    let mut fixture = Fixture::new();
    let still = fixture.frame(Piece::Orb);
    fixture.panel.hear(News::Again, fixture.now);
    assert_eq!(fixture.panel.wishes(), [Wish::Forward]);
    assert_eq!(fixture.pieces(), [Piece::Orb, Piece::Pill]);
    fixture.now += MS(210);
    assert!(fixture.frame(Piece::Orb).y >= still.y + 10.0);
    fixture.wait(3000);
    assert_eq!((fixture.frame(Piece::Orb), fixture.pieces()), (still, vec![Piece::Orb]));
    assert_eq!(fixture.panel.next(fixture.now), None);

    // Without motion the words are enough.
    fixture.panel.surround(Surroundings { taste: Taste { calm: true, ..Taste::default() }, ..around() });
    fixture.panel.hear(News::Again, fixture.now);
    fixture.now += MS(210);
    assert_eq!((fixture.frame(Piece::Orb), fixture.pieces()), (still, vec![Piece::Orb, Piece::Pill]));
}

#[test]
fn started_again_without_an_ai_it_asks_for_one() {
    let mut fixture = Fixture::with(Kept::default());
    fixture.panel.close_start();
    fixture.panel.hear(News::Again, fixture.now);
    assert!(fixture.pieces().contains(&Piece::Start));
    assert_eq!(fixture.panel.wishes(), [Wish::Forward, Wish::Keys(Piece::Start), Wish::Providers]);
}

#[test]
fn whoever_closes_the_first_window_finds_it_again() {
    let mut fixture = Fixture::with(Kept::default());
    fixture.panel.close_start();
    let pill = fixture.find(Piece::Pill).map(|shown| shown.view);
    assert!(matches!(pill, Some(View::Pill(pill)) if pill.status.text == "Choose an AI"));
    fixture.click_orb();
    assert!(fixture.pieces().contains(&Piece::Start));
    assert_eq!(fixture.acts(), []);
}

#[test]
fn where_to_get_an_ai_is_shown_in_the_browser() {
    let mut fixture = Fixture::with(Kept::default());
    fixture.click(Piece::Start, Spot::Get(2));
    assert_eq!(fixture.panel.wishes(), [Wish::Visit("https://opencode.ai".into())]);
    // Back in the window, it looks whether there is a new one.
    fixture.panel.keys(Piece::Start, true);
    assert_eq!(fixture.panel.wishes(), [Wish::Providers]);
}

#[test]
fn its_own_pointer_shows_where_it_acts() {
    use crate::hand::{Doing, Hand};
    let mut fixture = Fixture::new();
    let hand = Hand { seq: 1, place: Some((300.0, 400.0)), doing: Doing::Click };
    fixture.panel.hear(News::Hand(Some(hand)), fixture.now);
    let shown = fixture.find(Piece::Hand).expect("a pointer");
    assert_eq!(shown.rect.middle(), (300.0, 400.0));
    fixture.wait(1800);
    assert_eq!(fixture.pieces(), [Piece::Orb]);
}

#[test]
fn a_loud_word_moves_only_the_pupil() {
    let mut fixture = Fixture::new();
    let before = fixture.scene();
    fixture.set(|state| state.level = 0.9);
    let after = fixture.scene();
    assert!(before.len() == 1 && after.len() == 1 && before != after);
    fixture.set(|state| state.level = 0.0);
    fixture.wait(200);
    assert_eq!(fixture.scene(), before);
}
