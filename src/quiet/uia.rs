//! What a control of a Windows app says about itself, in the words that the rest of `quiet` knows from the Mac, and which
//! of its own ways a Windows control has for what is asked of it. Nothing here asks an app, so all of it is tested on
//! any system.

use super::menu::{Shortcut, key_name};
use super::{Facts, Rect};

/// The kinds of controls, by the numbers that UI Automation gives them.
mod kind {
    pub const BUTTON: i32 = 50000;
    pub const CHECK_BOX: i32 = 50002;
    pub const COMBO_BOX: i32 = 50003;
    pub const EDIT: i32 = 50004;
    pub const HYPERLINK: i32 = 50005;
    pub const IMAGE: i32 = 50006;
    pub const LIST_ITEM: i32 = 50007;
    pub const LIST: i32 = 50008;
    pub const MENU: i32 = 50009;
    pub const MENU_BAR: i32 = 50010;
    pub const MENU_ITEM: i32 = 50011;
    pub const PROGRESS_BAR: i32 = 50012;
    pub const RADIO_BUTTON: i32 = 50013;
    pub const SCROLL_BAR: i32 = 50014;
    pub const SLIDER: i32 = 50015;
    pub const SPINNER: i32 = 50016;
    pub const TAB: i32 = 50018;
    pub const TAB_ITEM: i32 = 50019;
    pub const TEXT: i32 = 50020;
    pub const TOOL_BAR: i32 = 50021;
    pub const TREE: i32 = 50023;
    pub const TREE_ITEM: i32 = 50024;
    pub const GROUP: i32 = 50026;
    pub const DATA_GRID: i32 = 50028;
    pub const DATA_ITEM: i32 = 50029;
    pub const DOCUMENT: i32 = 50030;
    pub const SPLIT_BUTTON: i32 = 50031;
    pub const WINDOW: i32 = 50032;
    pub const HEADER_ITEM: i32 = 50035;
    pub const TABLE: i32 = 50036;
    pub const SEPARATOR: i32 = 50038;
    pub const APP_BAR: i32 = 50040;
}

/// The kind that a web page or a written text has.
pub const DOCUMENT: i32 = kind::DOCUMENT;

/// `ExpandCollapseState`: nothing to open here.
const LEAF: i32 = 3;
const CLOSED: i32 = 0;
/// Who draws web pages, by the name that UI Automation gives them.
const BROWSERS: [&str; 3] = ["Chrome", "Gecko", "InternetExplorer"];

/// Everything that is asked about a control, in one question.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub kind: i32,
    pub name: String,
    pub help: String,
    /// Never read from a password field.
    pub value: Option<String>,
    pub frame: Rect,
    pub enabled: bool,
    pub focused: bool,
    pub password: bool,
    /// Who draws it: "Chrome", "XAML", "Win32".
    pub framework: String,
    /// The number of its own window, if it has one.
    pub window: isize,
    pub many_lines: bool,
    /// It takes text at its cursor, as the plain text fields of Windows do.
    pub inserts: bool,
    pub invokes: bool,
    /// A box that opens and lets one choose, but takes no other text.
    pub picks: bool,
    /// Off, on or neither, for what can be switched.
    pub on: Option<i32>,
    /// For what can be chosen among others.
    pub chosen: Option<bool>,
    /// Closed, open, partly open or never, for what can be opened.
    pub open: Option<i32>,
    /// It has a text as its value, and whether that can be written.
    pub writes: Option<bool>,
    /// Its value among numbers, and whether that can be set.
    pub number: Option<f64>,
    pub slides: bool,
    pub scrolls_down: bool,
    pub scrolls_across: bool,
    /// It can be brought into view.
    pub comes_into_view: bool,
    pub tells_text: bool,
    /// The older way of telling about controls knows something that a click does here.
    pub acts: bool,
}

/// What Windows is asked to do with a control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Invoke,
    Toggle,
    Select,
    Expand,
    Collapse,
    /// What the older way of telling about controls calls the default action.
    Default,
    IntoView,
}

impl Said {
    pub fn role(&self) -> &'static str {
        let is_used = self.chosen.is_some() || self.invokes || self.opens();
        match self.kind {
            kind::BUTTON if self.on.is_some() => "AXCheckBox",
            kind::BUTTON if self.opens() && !self.invokes => "AXPopUpButton",
            kind::BUTTON | kind::SPLIT_BUTTON => "AXButton",
            kind::CHECK_BOX => "AXCheckBox",
            // One that takes no text is a button with a menu. A plain one says that it takes text, but only its choices.
            kind::COMBO_BOX if self.picks => "AXPopUpButton",
            kind::COMBO_BOX if self.writes == Some(true) => "AXComboBox",
            kind::COMBO_BOX => "AXPopUpButton",
            kind::EDIT if self.many_lines => "AXTextArea",
            kind::EDIT => "AXTextField",
            kind::HYPERLINK => "AXLink",
            kind::IMAGE => "AXImage",
            // In a web page these are also the points of a plain list.
            kind::LIST_ITEM | kind::TREE_ITEM | kind::DATA_ITEM if is_used => "AXRow",
            kind::LIST => "AXList",
            kind::MENU => "AXMenu",
            kind::MENU_BAR => "AXMenuBar",
            kind::MENU_ITEM => "AXMenuItem",
            kind::PROGRESS_BAR => "AXProgressIndicator",
            kind::RADIO_BUTTON | kind::TAB_ITEM => "AXRadioButton",
            kind::SCROLL_BAR => "AXScrollBar",
            kind::SLIDER => "AXSlider",
            kind::SPINNER => "AXIncrementor",
            kind::TAB => "AXTabGroup",
            kind::TEXT => "AXStaticText",
            kind::TOOL_BAR | kind::APP_BAR => "AXToolbar",
            kind::TREE => "AXOutline",
            kind::DATA_GRID | kind::TABLE => "AXTable",
            kind::DOCUMENT if BROWSERS.contains(&self.framework.as_str()) => "AXWebArea",
            kind::DOCUMENT if self.writes == Some(true) || self.inserts || self.tells_text => "AXTextArea",
            kind::WINDOW => "AXWindow",
            kind::HEADER_ITEM if self.invokes => "AXButton",
            kind::GROUP if self.opens() => "AXDisclosureTriangle",
            kind::SEPARATOR => "AXSplitter",
            _ if self.scrolls_down || self.scrolls_across => "AXScrollArea",
            _ => "AXGroup",
        }
    }

    /// Nothing lies in these that anybody wants to know.
    pub fn is_leaf(&self) -> bool {
        // The parts of a box that is closed are its text and its arrow.
        self.picks && !self.is_open()
            || matches!(self.kind, kind::TEXT | kind::IMAGE | kind::SEPARATOR | kind::SCROLL_BAR | kind::PROGRESS_BAR)
    }

    /// A box of choices that Windows draws, with a window for itself and one for its list.
    pub fn is_windows_own_box(&self) -> bool {
        self.kind == kind::COMBO_BOX && self.window != 0
    }

    /// Whether `child`, which Windows says lies in this one, really does. The list of a box lies on the desktop beside the
    /// windows of all apps, and while it is open Windows names every one of these as a part of the box too.
    pub fn holds(&self, child: &Said) -> bool {
        !self.is_windows_own_box()
            || matches!(
                child.kind,
                kind::LIST | kind::LIST_ITEM | kind::EDIT | kind::BUTTON | kind::SCROLL_BAR | kind::TEXT
            )
    }

    /// Whether its text is worth asking for. The one of a link is where it leads.
    pub fn has_text(&self) -> bool {
        !self.password
            && matches!(self.kind, kind::EDIT | kind::COMBO_BOX | kind::DOCUMENT | kind::SPINNER | kind::SLIDER)
    }

    pub fn is_menu(&self) -> bool {
        self.kind == kind::MENU
    }

    /// Whether it opens, and is open now.
    pub fn is_open(&self) -> bool {
        self.opens() && self.open != Some(CLOSED)
    }

    fn opens(&self) -> bool {
        self.open.is_some_and(|state| state != LEAF)
    }

    pub fn facts(&self) -> Facts {
        let role = self.role();
        let subrole = match self.kind {
            _ if self.password => "AXSecureTextField",
            kind::TAB_ITEM => "AXTabButton",
            _ => "",
        };
        let yes = |on: bool| Some(if on { "1" } else { "0" }.to_string());
        let value = match role {
            _ if self.password => None,
            "AXCheckBox" => self.on.map(|state| state.to_string()),
            "AXRadioButton" => self.chosen.or(self.on.map(|state| state == 1)).and_then(yes),
            "AXDisclosureTriangle" => yes(self.open != Some(CLOSED)),
            "AXSlider" | "AXIncrementor" | "AXProgressIndicator" | "AXScrollBar" => {
                self.number.map(|n| n.to_string()).or(self.value.clone())
            }
            "AXStaticText" => Some(self.name.clone()),
            _ => self.value.clone(),
        };
        let name = [&self.name, &self.help].into_iter().find(|text| !text.trim().is_empty());
        Facts {
            role: role.into(),
            subrole: subrole.into(),
            label: name.filter(|_| role != "AXStaticText").cloned().unwrap_or_default(),
            value,
            enabled: self.enabled,
            focused: self.focused,
            selected: self.chosen == Some(true),
            frame: self.frame,
        }
    }

    /// How this control does what the Mac calls `action`, or none if it does not.
    pub fn way(&self, action: &str) -> Option<Way> {
        let role = self.role();
        let invoke = self.invokes.then_some(Way::Invoke);
        let toggle = self.on.map(|_| Way::Toggle);
        let select = self.chosen.map(|_| Way::Select);
        let open = self.opens().then_some(if self.open == Some(CLOSED) { Way::Expand } else { Way::Collapse });
        let old = self.acts.then_some(Way::Default);
        match (action, role) {
            ("AXPress", "AXCheckBox") => toggle.or(invoke).or(old),
            ("AXPress", "AXRadioButton") => select.or(invoke).or(old),
            // A click chooses it, and only two of them open it.
            ("AXPress", "AXRow") => {
                if select.is_some() {
                    None
                } else {
                    invoke.or(toggle).or(open)
                }
            }
            ("AXPress", "AXPopUpButton" | "AXDisclosureTriangle") => open.or(invoke).or(old),
            ("AXPress", "AXMenuItem") => open.or(invoke).or(toggle).or(select).or(old),
            ("AXPress", "AXButton" | "AXLink" | "AXImage") => invoke.or(toggle).or(open).or(old),
            ("AXPress", "AXGroup") => invoke.or(toggle),
            ("AXOpen", "AXRow") => invoke.or(open).or(old),
            ("AXScrollToVisible", _) => self.comes_into_view.then_some(Way::IntoView),
            _ => None,
        }
    }

    pub fn settable(&self, name: &str) -> bool {
        let takes = self.enabled && !self.password;
        let whole = self.writes == Some(true) || self.slides;
        match name {
            "AXValue" => takes && whole,
            "AXSelectedText" => takes && self.inserts,
            "AXSelectedTextRange" => takes && self.tells_text,
            "AXSelected" => self.enabled && self.chosen.is_some(),
            // An app in the background gives its keyboard to no field. What takes text without it does not need it.
            "AXFocused" => takes && self.facts().is_text() && (whole || self.inserts),
            _ => false,
        }
    }
}

/// The keys at the end of a menu item, as in "Save\tCtrl+S".
pub fn shortcut(item: &str) -> Option<Shortcut> {
    let keys = item.split_once('\t')?.1.trim();
    // The last one can be the plus itself.
    let (held, key) = match keys.strip_suffix('+') {
        Some(held) => (held.trim_end_matches('+'), "+"),
        None => keys.rsplit_once('+').unwrap_or(("", keys)),
    };
    let mut found = Shortcut { key: written(key.trim())?, ..Shortcut::default() };
    for name in held.split('+').map(str::trim).filter(|name| !name.is_empty()) {
        match name.to_lowercase().as_str() {
            "ctrl" | "control" | "strg" => found.ctrl = true,
            "shift" | "umschalt" => found.shift = true,
            "alt" => found.alt = true,
            "win" | "windows" => found.meta = true,
            _ => return None,
        }
    }
    Some(found)
}

/// The one name of a key that a menu writes in its own way.
fn written(key: &str) -> Option<String> {
    let name = key_name(key);
    let is_function_key = name.strip_prefix('f').is_some_and(|n| n.parse::<u8>().is_ok());
    Some(match name.as_str() {
        "entf" => "delete".into(),
        "eingabe" => "enter".into(),
        "leertaste" => "space".into(),
        "pgup" | "page up" => "pageup".into(),
        "pgdn" | "pgdown" | "page down" => "pagedown".into(),
        "back" => "backspace".into(),
        "enter" | "escape" | "delete" | "space" | "tab" | "backspace" | "home" | "end" | "pageup" | "pagedown"
        | "up" | "down" | "left" | "right" => name,
        _ if is_function_key || name.chars().count() == 1 => name,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Modifier;

    fn said(kind: i32) -> Said {
        Said { kind, name: "It".into(), enabled: true, ..Said::default() }
    }

    #[test]
    fn a_button_is_pressed_and_a_greyed_out_one_says_so() {
        let button = Said { invokes: true, ..said(kind::BUTTON) };
        assert_eq!((button.role(), button.way("AXPress")), ("AXButton", Some(Way::Invoke)));
        assert!(!Said { enabled: false, ..button }.facts().enabled);
        // An old program tells only that something happens on a click.
        assert_eq!(Said { acts: true, ..said(kind::BUTTON) }.way("AXPress"), Some(Way::Default));
        assert_eq!(said(kind::BUTTON).way("AXPress"), None);
    }

    #[test]
    fn what_shows_a_state_tells_it_so_that_a_click_can_be_proved() {
        let tick = Said { on: Some(1), ..said(kind::CHECK_BOX) };
        assert_eq!((tick.facts().value.as_deref(), tick.way("AXPress")), (Some("1"), Some(Way::Toggle)));
        let bold = Said { on: Some(0), ..said(kind::BUTTON) };
        assert_eq!((bold.role(), bold.facts().value.as_deref()), ("AXCheckBox", Some("0")));
        let tab = Said { chosen: Some(true), ..said(kind::TAB_ITEM) }.facts();
        assert_eq!((tab.subrole.as_str(), tab.selected, tab.value.as_deref()), ("AXTabButton", true, Some("1")));
        let expander = Said { open: Some(CLOSED), ..said(kind::GROUP) };
        assert_eq!((expander.role(), expander.way("AXPress")), ("AXDisclosureTriangle", Some(Way::Expand)));
        assert_eq!(Said { open: Some(1), ..expander }.way("AXPress"), Some(Way::Collapse));
    }

    #[test]
    fn one_click_chooses_a_file_and_two_open_it() {
        let file = Said { chosen: Some(false), invokes: true, ..said(kind::LIST_ITEM) };
        assert_eq!((file.role(), file.way("AXPress"), file.way("AXOpen")), ("AXRow", None, Some(Way::Invoke)));
        assert!(file.settable("AXSelected"));
        // The points of a list in an article are nothing to click.
        assert_eq!(said(kind::LIST_ITEM).role(), "AXGroup");
    }

    #[test]
    fn only_what_can_hold_something_is_asked_for_more() {
        assert!(said(kind::TEXT).is_leaf() && !said(kind::GROUP).is_leaf());
        // Where a link leads would only fill the list.
        assert!(said(kind::EDIT).has_text() && said(DOCUMENT).has_text() && !said(kind::HYPERLINK).has_text());
        assert!(said(kind::MENU).is_menu() && !said(kind::MENU_BAR).is_menu());
    }

    #[test]
    fn a_box_of_choices_opens_on_a_click_and_is_no_field() {
        let colour = Said { picks: true, writes: Some(true), open: Some(CLOSED), ..said(kind::COMBO_BOX) };
        assert_eq!((colour.role(), colour.way("AXPress")), ("AXPopUpButton", Some(Way::Expand)));
        assert!(colour.is_leaf() && !colour.is_open() && !colour.facts().is_text());
        assert!(!Said { open: Some(1), ..colour.clone() }.is_leaf(), "open, its list lies in it");
        // One that also takes a text of one's own.
        assert_eq!(Said { picks: false, ..colour }.role(), "AXComboBox");
    }

    #[test]
    fn the_windows_of_other_apps_do_not_lie_in_an_open_box() {
        let colour = Said { picks: true, open: Some(1), window: 42, ..said(kind::COMBO_BOX) };
        assert!([kind::LIST, kind::EDIT, kind::BUTTON].map(said).iter().all(|part| colour.holds(part)));
        assert!(
            [kind::WINDOW, kind::GROUP, kind::TOOL_BAR, DOCUMENT].map(said).iter().all(|other| !colour.holds(other))
        );
        // The page or the app draws this one itself, and nothing strange gets into it.
        assert!(Said { window: 0, ..colour }.holds(&said(kind::GROUP)));
        assert!(said(kind::GROUP).holds(&said(kind::WINDOW)));
    }

    #[test]
    fn a_password_field_tells_nothing_and_takes_nothing() {
        let field = Said {
            password: true,
            value: Some("secret".into()),
            writes: Some(true),
            inserts: true,
            tells_text: true,
            ..said(kind::EDIT)
        };
        let facts = field.facts();
        assert!(facts.is_secret() && facts.value.is_none());
        for name in ["AXValue", "AXSelectedText", "AXSelectedTextRange", "AXFocused"] {
            assert!(!field.settable(name), "{name}");
        }
        assert!(!field.has_text(), "it is not even asked for");
    }

    #[test]
    fn only_a_field_that_takes_text_without_the_keyboard_is_given_it_in_the_background() {
        assert!(Said { writes: Some(true), ..said(kind::EDIT) }.settable("AXFocused"));
        assert!(Said { inserts: true, ..said(kind::DOCUMENT) }.settable("AXFocused"));
        assert!(!Said { tells_text: true, ..said(kind::DOCUMENT) }.settable("AXFocused"));
        assert!(!Said { writes: Some(false), ..said(kind::EDIT) }.settable("AXFocused"));
    }

    #[test]
    fn a_page_is_told_from_a_text_that_is_written() {
        let page = Said { framework: "Chrome".into(), tells_text: true, ..said(kind::DOCUMENT) };
        assert_eq!(page.role(), "AXWebArea");
        assert_eq!(Said { framework: "Win32".into(), ..page }.role(), "AXTextArea");
        let list =
            Said { open: Some(CLOSED), writes: Some(false), value: Some("Blue".into()), ..said(kind::COMBO_BOX) };
        assert_eq!((list.role(), list.way("AXPress")), ("AXPopUpButton", Some(Way::Expand)));
        assert_eq!(Said { writes: Some(true), ..list }.role(), "AXComboBox");
    }

    #[test]
    fn words_are_told_the_way_that_names_the_control_around_them() {
        let words = said(kind::TEXT).facts();
        assert_eq!(
            (words.role.as_str(), words.label.as_str(), words.value.as_deref()),
            ("AXStaticText", "", Some("It"))
        );
        let hint = Said { name: " ".into(), help: "Close".into(), ..said(kind::BUTTON) };
        assert_eq!(hint.facts().label, "Close");
    }

    #[test]
    fn the_keys_of_a_menu_item_are_read_as_it_writes_them() {
        for (item, key, held) in [
            ("&Save\tCtrl+S", "s", &[Modifier::Ctrl][..]),
            ("Save &as\tCtrl+Shift+S", "s", &[Modifier::Ctrl, Modifier::Shift]),
            ("Speichern\tStrg+S", "s", &[Modifier::Ctrl]),
            ("Zoom in\tCtrl++", "+", &[Modifier::Ctrl]),
            ("Refresh\tF5", "f5", &[]),
            ("Delete\tDel", "delete", &[]),
            ("Exit\tAlt+F4", "f4", &[Modifier::Alt]),
        ] {
            assert_eq!(shortcut(item), Some(Shortcut::new(key, held)), "{item}");
        }
        assert!(crate::quiet::needs_keyboard(&shortcut("Copy\tCtrl+C").unwrap()));
        assert!(!crate::quiet::needs_keyboard(&shortcut("Save\tCtrl+S").unwrap()));
        assert!(!crate::quiet::needs_keyboard(&shortcut("Copy the path\tCtrl+Shift+C").unwrap()));
        for item in ["Open", "Recent\tC:\\letters\\a.txt", "Play\tDouble click"] {
            assert_eq!(shortcut(item), None, "{item}");
        }
    }
}
