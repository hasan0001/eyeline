//! What the apps of a Linux desktop say about their controls through AT-SPI, in the words that the Mac has for the same.
//! Nothing here asks an app, so it is tested on any system.

use super::menu::{Shortcut, key_name};
use super::{Facts, Rect};

/// The numbers that AT-SPI has for kinds of controls.
mod role {
    pub const CHECK_BOX: u32 = 7;
    pub const CHECK_MENU_ITEM: u32 = 8;
    pub const COMBO_BOX: u32 = 11;
    pub const DESKTOP: u32 = 14;
    pub const DIALOG: u32 = 16;
    pub const FRAME: u32 = 23;
    pub const ICON: u32 = 26;
    pub const IMAGE: u32 = 27;
    pub const LABEL: u32 = 29;
    pub const LIST: u32 = 31;
    pub const LIST_ITEM: u32 = 32;
    pub const MENU: u32 = 33;
    pub const MENU_BAR: u32 = 34;
    pub const MENU_ITEM: u32 = 35;
    pub const PAGE_TAB: u32 = 37;
    pub const PAGE_TAB_LIST: u32 = 38;
    pub const PASSWORD: u32 = 40;
    pub const POPUP_MENU: u32 = 41;
    pub const PROGRESS_BAR: u32 = 42;
    pub const BUTTON: u32 = 43;
    pub const RADIO_BUTTON: u32 = 44;
    pub const RADIO_MENU_ITEM: u32 = 45;
    pub const SCROLL_BAR: u32 = 48;
    pub const SCROLL_PANE: u32 = 49;
    pub const SEPARATOR: u32 = 50;
    pub const SLIDER: u32 = 51;
    pub const SPIN_BUTTON: u32 = 52;
    pub const TABLE: u32 = 55;
    pub const TABLE_CELL: u32 = 56;
    pub const COLUMN_HEADER: u32 = 57;
    pub const TEAROFF: u32 = 59;
    pub const TERMINAL: u32 = 60;
    pub const TEXT: u32 = 61;
    pub const TOGGLE_BUTTON: u32 = 62;
    pub const TOOL_BAR: u32 = 63;
    pub const TREE: u32 = 65;
    pub const TREE_TABLE: u32 = 66;
    pub const WINDOW: u32 = 69;
    pub const PARAGRAPH: u32 = 73;
    pub const APPLICATION: u32 = 75;
    pub const ENTRY: u32 = 79;
    pub const DOCUMENT_FRAME: u32 = 82;
    pub const HEADING: u32 = 83;
    pub const LINK: u32 = 88;
    pub const TABLE_ROW: u32 = 90;
    pub const TREE_ITEM: u32 = 91;
    pub const DOCUMENT_TEXT: u32 = 94;
    pub const DOCUMENT_WEB: u32 = 95;
    pub const LIST_BOX: u32 = 98;
    pub const STATIC: u32 = 116;
    pub const BUTTON_MENU: u32 = 129;
    pub const SWITCH: u32 = 130;
}

/// The bits that say how a control is.
mod state {
    pub const ACTIVE: u32 = 1;
    pub const CHECKED: u32 = 4;
    pub const EDITABLE: u32 = 7;
    pub const EXPANDABLE: u32 = 9;
    pub const EXPANDED: u32 = 10;
    pub const FOCUSED: u32 = 12;
    pub const MULTI_LINE: u32 = 17;
    pub const PRESSED: u32 = 20;
    pub const SELECTABLE: u32 = 22;
    pub const SELECTED: u32 = 23;
    pub const SENSITIVE: u32 = 24;
    pub const SHOWING: u32 = 25;
    pub const VERTICAL: u32 = 29;
    pub const READ_ONLY: u32 = 43;
}

/// Where a value lies, and the least that it moves by.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Range {
    pub now: f64,
    pub least: f64,
    pub most: f64,
    pub step: f64,
}

/// What an app said about one control.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub role: u32,
    pub name: String,
    pub help: String,
    pub states: u64,
    pub frame: Rect,
    /// The parts of AT-SPI that it offers, by the last word of their names.
    pub offers: Vec<String>,
    /// Its actions: the name of each, and the keys for it.
    pub actions: Vec<(String, String)>,
    pub text: Option<String>,
    pub range: Option<Range>,
    /// Which library drew it, such as "gtk" or "Qt".
    pub toolkit: String,
}

/// Where something is that nobody can see. Whoever looks for what is seen passes it by, with all that it holds.
const NOWHERE: Rect = Rect { x: -1e7, y: -1e7, w: 0.0, h: 0.0 };

/// The names that the libraries have for a click, the usual ones first.
const PRESSES: [&str; 13] = [
    "click",
    "press",
    "toggle",
    "jump",
    "activate",
    "check",
    "uncheck",
    "switch",
    "open",
    "select",
    "dodefault",
    "expand",
    "collapse",
];
const OPENS: [&str; 3] = ["activate", "open", "expand or contract"];
const MENUS: [&str; 5] = ["showmenu", "show_menu", "showcontextmenu", "popup", "menu"];

impl Said {
    fn is(&self, bit: u32) -> bool {
        self.states >> bit & 1 == 1
    }

    pub fn offers(&self, what: &str) -> bool {
        self.offers.iter().any(|known| known == what)
    }

    /// Whether it is on the screen. What is not has no place worth knowing.
    pub fn is_shown(&self) -> bool {
        self.is(state::SHOWING)
    }

    pub fn is_active(&self) -> bool {
        self.is(state::ACTIVE)
    }

    pub fn is_window(&self) -> bool {
        matches!(self.role, role::FRAME | role::DIALOG | role::WINDOW)
    }

    /// The name in the label beside it, if there is one.
    pub fn take_label(&mut self, label: Option<String>) {
        let label = label.map(|label| label.trim().trim_end_matches(':').to_string()).filter(|label| !label.is_empty());
        if self.is_box() {
            self.text = Some(std::mem::take(&mut self.name)).filter(|chosen| !chosen.is_empty());
            // One without any name has to keep the same one whatever is chosen.
            self.name = label.or(Some(self.help.clone()).filter(|help| !help.is_empty())).unwrap_or("choice".into());
        } else if let Some(label) = label {
            self.name = label;
        }
    }

    /// The app itself, or all of them.
    pub fn is_app(&self) -> bool {
        matches!(self.role, role::APPLICATION | role::DESKTOP)
    }

    /// A window without a frame of its own, as menus have.
    pub fn is_popup(&self) -> bool {
        self.is_shown() && matches!(self.role, role::WINDOW | role::MENU | role::POPUP_MENU)
    }

    pub fn is_secret(&self) -> bool {
        self.role == role::PASSWORD
    }

    /// A box that opens and lets one choose, but takes no other text.
    pub fn is_box(&self) -> bool {
        self.role == role::COMBO_BOX && !self.writes()
    }

    pub fn is_menu_bar(&self) -> bool {
        self.role == role::MENU_BAR
    }

    /// A menu that is open and hangs on nothing in a window.
    pub fn is_open_menu(&self) -> bool {
        self.role() == "AXMenu" && self.is_shown()
    }

    pub fn is_scroll_bar(&self, across: bool) -> bool {
        self.role == role::SCROLL_BAR
            && self.is(state::VERTICAL) != across
            && self.range.is_some_and(|r| r.most > r.least)
    }

    pub fn is_tab_list(&self) -> bool {
        self.role == role::PAGE_TAB_LIST
    }

    /// The tab whose page is shown.
    pub fn is_chosen_tab(&self) -> bool {
        self.role == role::PAGE_TAB && self.is(state::SELECTED)
    }

    /// Nothing lies in these that anybody wants to know.
    pub fn is_leaf(&self) -> bool {
        matches!(self.role, role::LABEL | role::IMAGE | role::SEPARATOR | role::SCROLL_BAR | role::PROGRESS_BAR)
    }

    /// Whether its text is worth asking for. That of a password field never is.
    pub fn has_text(&self) -> bool {
        let field =
            matches!(self.role, role::ENTRY | role::TEXT | role::COMBO_BOX | role::SPIN_BUTTON | role::DOCUMENT_TEXT);
        field && self.offers("Text") && !self.is_secret()
    }

    /// Fields often have their name only in a label beside them. A box of choices calls itself by what was chosen.
    pub fn needs_label(&self) -> bool {
        if self.is_box() {
            return true;
        }
        let named = matches!(self.role(), "AXTextField" | "AXTextArea" | "AXComboBox" | "AXPopUpButton" | "AXSlider");
        named && self.name.trim().is_empty()
    }

    fn writes(&self) -> bool {
        self.offers("EditableText") && self.is(state::EDITABLE) && !self.is(state::READ_ONLY) && !self.is_secret()
    }

    /// Whether it is part of a web page, whose editors would lose their form by a text that is put in from outside.
    fn is_web(&self) -> bool {
        let name = self.toolkit.to_lowercase();
        ["chrom", "gecko", "webkit", "mozilla"].iter().any(|web| name.contains(web))
    }

    pub fn role(&self) -> &'static str {
        match self.role {
            role::BUTTON | role::COLUMN_HEADER => "AXButton",
            role::TOGGLE_BUTTON | role::CHECK_BOX | role::SWITCH => "AXCheckBox",
            role::RADIO_BUTTON | role::PAGE_TAB => "AXRadioButton",
            role::BUTTON_MENU => "AXPopUpButton",
            role::COMBO_BOX if self.writes() => "AXComboBox",
            role::COMBO_BOX => "AXPopUpButton",
            role::PASSWORD => "AXTextField",
            role::SPIN_BUTTON => "AXIncrementor",
            role::ENTRY | role::TEXT if self.is(state::MULTI_LINE) => "AXTextArea",
            role::ENTRY => "AXTextField",
            role::TEXT if self.is(state::EDITABLE) => "AXTextField",
            role::DOCUMENT_TEXT if self.is(state::EDITABLE) => "AXTextArea",
            role::TERMINAL => "AXTextArea",
            role::LINK => "AXLink",
            role::LABEL | role::STATIC | role::PARAGRAPH | role::TEXT => "AXStaticText",
            role::HEADING => "AXHeading",
            role::IMAGE => "AXImage",
            role::MENU_BAR => "AXMenuBar",
            // What a person clicks to open a menu has the same kind as the menu that opens, which nobody can click.
            role::MENU if !self.offers("Action") => "AXMenu",
            role::MENU | role::MENU_ITEM | role::CHECK_MENU_ITEM | role::RADIO_MENU_ITEM | role::TEAROFF => {
                "AXMenuItem"
            }
            role::POPUP_MENU => "AXMenu",
            role::PAGE_TAB_LIST => "AXTabGroup",
            role::PROGRESS_BAR => "AXProgressIndicator",
            role::SCROLL_BAR => "AXScrollBar",
            role::SCROLL_PANE => "AXScrollArea",
            role::SEPARATOR => "AXSplitter",
            role::SLIDER => "AXSlider",
            role::TOOL_BAR => "AXToolbar",
            role::LIST | role::LIST_BOX => "AXList",
            role::TREE => "AXOutline",
            role::TABLE | role::TREE_TABLE => "AXTable",
            role::LIST_ITEM | role::TREE_ITEM | role::TABLE_ROW | role::TABLE_CELL | role::ICON
                if self.is(state::SELECTABLE) || self.click(&PRESSES).is_some() =>
            {
                "AXRow"
            }
            role::DOCUMENT_WEB | role::DOCUMENT_FRAME if self.is_web() => "AXWebArea",
            _ if self.is_window() => "AXWindow",
            _ => "AXGroup",
        }
    }

    pub fn facts(&self) -> Facts {
        let role = self.role();
        let subrole = match self.role {
            role::PASSWORD => "AXSecureTextField",
            role::PAGE_TAB => "AXTabButton",
            _ => "",
        };
        let yes = |on: bool| Some(if on { "1" } else { "0" }.to_string());
        let value = match role {
            _ if self.is_secret() => None,
            "AXCheckBox" => yes(self.is(state::CHECKED) || self.is(state::PRESSED)),
            "AXRadioButton" => yes(self.is(state::CHECKED) || self.is(state::SELECTED)),
            "AXSlider" | "AXIncrementor" | "AXProgressIndicator" | "AXScrollBar" => {
                self.range.map(|r| r.now.to_string())
            }
            "AXStaticText" => Some(self.name.clone()).filter(|name| !name.is_empty()).or(self.text.clone()),
            _ => self.text.clone(),
        };
        // Gtk fills up the names of its menus with spaces.
        let name = [&self.name, &self.help].into_iter().map(|text| text.trim()).find(|text| !text.is_empty());
        Facts {
            role: role.into(),
            subrole: subrole.into(),
            label: name.filter(|_| role != "AXStaticText").unwrap_or_default().into(),
            value,
            enabled: self.is(state::SENSITIVE),
            focused: self.is(state::FOCUSED),
            selected: self.is(state::SELECTED),
            frame: if self.is_shown() { self.frame } else { NOWHERE },
        }
    }

    /// The place of the first of these names among its actions.
    fn click(&self, names: &[&str]) -> Option<usize> {
        names.iter().find_map(|name| self.actions.iter().position(|(known, _)| known.eq_ignore_ascii_case(name)))
    }

    /// Which of its actions does what the Mac calls `action`.
    pub fn way(&self, action: &str) -> Option<usize> {
        let is_row = self.role() == "AXRow";
        match action {
            // One click chooses a row, and that is asked for in another way.
            "AXPress" if is_row && self.is(state::SELECTABLE) => None,
            "AXPress" if !self.is(state::SENSITIVE) => None,
            "AXPress" => self.click(&PRESSES),
            "AXOpen" => self.click(&OPENS),
            "AXShowMenu" => self.click(&MENUS),
            // Into a field of one line, that is what Return does.
            "AXConfirm" if self.role() == "AXTextField" => self.click(&["activate"]),
            _ => None,
        }
    }

    pub fn settable(&self, name: &str) -> bool {
        let takes = self.is(state::SENSITIVE) && !self.is_secret();
        match name {
            "AXValue" if self.role == role::SLIDER || self.role == role::SPIN_BUTTON => takes && self.range.is_some(),
            "AXValue" => takes && self.writes(),
            "AXSelectedText" => takes && self.writes() && !self.is_web(),
            "AXSelectedTextRange" => takes && self.offers("Text") && self.facts().is_text(),
            "AXSelected" => self.is(state::SENSITIVE) && self.is(state::SELECTABLE),
            // An app in the background gives its keyboard to no field. What takes text without it does not need it.
            "AXFocused" => takes && self.facts().is_text() && self.writes(),
            _ => false,
        }
    }

    /// Whether it opens and closes, and is open.
    pub fn is_open(&self) -> Option<bool> {
        self.is(state::EXPANDABLE).then(|| self.is(state::EXPANDED))
    }

    /// How much of an area lies outside of its view, in points, if one notch of the wheel moves it by `notch`.
    pub fn hidden(range: Range, notch: f64) -> f64 {
        /// Libraries that count in lines move by three of them for a notch.
        const LINES: f64 = 3.0;
        let all = range.most - range.least;
        // Whoever counts in points moves by many of them at a time.
        if range.step > 0.0 && range.step < 8.0 { all * notch / (range.step * LINES) } else { all }
    }
}

/// The keys of a menu item. They come after two semicolons, behind the letters that lead to the item in an open menu.
pub fn shortcut(keys: &str) -> Option<Shortcut> {
    let mut rest = keys.rsplit(';').next()?.trim();
    let mut found = Shortcut::default();
    while let Some((held, more)) = rest.strip_prefix('<').and_then(|rest| rest.split_once('>')) {
        match held.to_lowercase().as_str() {
            "primary" | "control" | "ctrl" | "ctl" => found.ctrl = true,
            "shift" | "shft" => found.shift = true,
            "alt" | "mod1" => found.alt = true,
            "super" | "meta" | "mod4" => found.meta = true,
            _ => return None,
        }
        rest = more;
    }
    // Others write them as they are shown.
    while let Some((held, more)) = rest.split_once('+').filter(|(held, more)| !held.is_empty() && !more.is_empty()) {
        match held.trim().to_lowercase().as_str() {
            "ctrl" | "control" | "strg" => found.ctrl = true,
            "shift" | "umschalt" => found.shift = true,
            "alt" => found.alt = true,
            "meta" | "super" => found.meta = true,
            _ => return None,
        }
        rest = more;
    }
    found.key = match rest.trim().to_lowercase().as_str() {
        "" => return None,
        "return" | "kp_enter" => "enter".into(),
        "page_up" | "prior" | "pgup" => "pageup".into(),
        "page_down" | "next" | "pgdown" => "pagedown".into(),
        "plus" => "+".into(),
        "minus" => "-".into(),
        "comma" => ",".into(),
        "period" => ".".into(),
        "slash" => "/".into(),
        "equal" => "=".into(),
        "question" => "?".into(),
        other => key_name(other),
    };
    Some(found)
}

/// How many units of UTF-16 the first characters of a text take, and how many characters the first units are.
pub fn units(text: &str, characters: usize) -> usize {
    text.chars().take(characters).map(char::len_utf16).sum()
}

pub fn characters(text: &str, units: usize) -> usize {
    let mut left = units;
    let fits = |c: &char| {
        let takes = c.len_utf16();
        let fits = takes <= left;
        left -= takes.min(left);
        fits
    };
    text.chars().take_while(fits).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Modifier;

    /// What the text editor Mousepad says, by the numbers that it has for how a control is.
    fn said(role: u32, states: &[u32], offers: &[&str]) -> Said {
        Said {
            role,
            name: "It".into(),
            states: states.iter().fold(0, |all, bit| all | 1 << bit),
            offers: offers.iter().map(|what| what.to_string()).collect(),
            frame: Rect { x: 1.0, y: 2.0, w: 30.0, h: 40.0 },
            toolkit: "gtk".into(),
            ..Said::default()
        }
    }

    fn acts(said: Said, name: &str, keys: &str) -> Said {
        Said { actions: vec![(name.into(), keys.into())], ..said }
    }

    #[test]
    fn a_button_is_pressed_and_a_greyed_out_one_says_so() {
        let button = acts(said(43, &[8, 11, 24, 25, 30], &["Action"]), "Click", "");
        assert_eq!((button.role(), button.way("AXPress")), ("AXButton", Some(0)));
        assert!(button.facts().enabled);
        let greyed = Said { states: 1 << 11 | 1 << 25 | 1 << 30, ..button };
        assert_eq!((greyed.facts().enabled, greyed.way("AXPress")), (false, None));
    }

    #[test]
    fn what_is_not_on_the_screen_has_no_place() {
        let frame = Rect { x: -2147483648.0, y: -2147483648.0, w: 1.0, h: 1.0 };
        let item = Said { frame, name: "Save As...      ".into(), ..said(35, &[8, 22, 24, 30], &["Action"]) };
        let facts = item.facts();
        assert_eq!((facts.frame, facts.label.as_str()), (NOWHERE, "Save As..."));
        assert_eq!(said(43, &[25], &[]).facts().frame.w, 30.0);
    }

    #[test]
    fn what_shows_a_state_tells_it_so_that_a_click_can_be_proved() {
        let tick = |bits: &[u32]| said(7, bits, &["Action"]).facts().value;
        assert_eq!((tick(&[24, 4]), tick(&[24])), (Some("1".into()), Some("0".into())));
        let tab = said(37, &[22, 23, 24], &[]).facts();
        assert_eq!((tab.subrole.as_str(), tab.selected, tab.value.as_deref()), ("AXTabButton", true, Some("1")));
    }

    #[test]
    fn a_menu_that_is_open_is_told_from_the_item_that_opens_it() {
        let file = acts(said(33, &[8, 22, 24, 25, 30], &["Action", "Selection"]), "Click", "<Alt>f;<Alt>f;");
        assert_eq!((file.role(), file.is_open_menu(), file.way("AXPress")), ("AXMenuItem", false, Some(0)));
        let open = said(33, &[8, 24, 25, 30], &["Selection"]);
        assert_eq!((open.role(), open.is_open_menu()), ("AXMenu", true));
    }

    #[test]
    fn a_box_keeps_its_name_whatever_is_chosen_in_it() {
        let named = |chosen: &str, label: Option<&str>| {
            let mut colour = Said { name: chosen.into(), ..said(11, &[8, 24, 25], &["Action"]) };
            assert!(colour.needs_label());
            colour.take_label(label.map(str::to_string));
            let facts = colour.facts();
            (facts.role, facts.label, facts.value)
        };
        let is = |label: &str, value: Option<&str>| ("AXPopUpButton".into(), label.into(), value.map(str::to_string));
        assert_eq!(named("", Some("Colour:")), is("Colour", None));
        assert_eq!(named("Blue", Some("Colour:")), is("Colour", Some("Blue")));
        assert_eq!(named("Blue", None), is("choice", Some("Blue")));
        let mut field = Said { name: String::new(), ..said(79, &[7, 24, 25], &["Text", "EditableText"]) };
        field.take_label(Some("Name:".into()));
        assert_eq!(field.facts().label, "Name");
    }

    #[test]
    fn a_password_field_tells_nothing_and_takes_nothing() {
        let field = said(40, &[7, 11, 24, 25, 26], &["Text", "EditableText", "Action"]);
        let field = Said { text: Some("secret".into()), ..acts(field, "activate", "") };
        assert!(field.facts().is_secret() && field.facts().value.is_none() && !field.has_text());
        for name in ["AXValue", "AXSelectedText", "AXSelectedTextRange", "AXFocused"] {
            assert!(!field.settable(name), "{name}");
        }
    }

    #[test]
    fn a_field_takes_text_and_one_of_a_web_page_only_as_a_whole() {
        let field = said(79, &[7, 11, 24, 25, 26], &["Text", "EditableText"]);
        assert_eq!(field.role(), "AXTextField");
        assert!(field.settable("AXSelectedText") && field.settable("AXValue") && field.settable("AXFocused"));
        let web = Said { toolkit: "Chromium".into(), ..field.clone() };
        assert!(!web.settable("AXSelectedText") && web.settable("AXValue"));
        assert_eq!(said(61, &[7, 17, 24, 25], &["Text", "EditableText"]).role(), "AXTextArea");
        // A text that nobody can write into is to be read.
        assert_eq!(said(61, &[24, 25], &["Text"]).role(), "AXStaticText");
        let read_only = Said { states: field.states | 1 << 43, ..field };
        assert!(!read_only.settable("AXValue"));
    }

    #[test]
    fn one_click_chooses_a_file_and_two_open_it() {
        let file = acts(said(56, &[22, 24, 25], &["Action"]), "activate", "");
        assert_eq!((file.role(), file.way("AXPress"), file.way("AXOpen")), ("AXRow", None, Some(0)));
        assert!(file.settable("AXSelected"));
        assert_eq!(said(32, &[24, 25], &[]).role(), "AXGroup", "a point of a list in an article");
    }

    #[test]
    fn the_keys_of_a_menu_item_are_read_in_the_ways_they_are_written() {
        let new = |key: &str, held: &[Modifier]| Some(Shortcut::new(key, held));
        use Modifier::{Alt, Ctrl, Shift};
        assert_eq!(shortcut("n;<Alt>f:n;<Primary>n"), new("n", &[Ctrl]));
        assert_eq!(shortcut("a;<Alt>f:a;<Primary><Shift>s"), new("s", &[Ctrl, Shift]));
        assert_eq!(shortcut("d;<Alt>e:d;Delete"), new("delete", &[]));
        assert_eq!(shortcut("c;<Alt>h:c;F1"), new("f1", &[]));
        assert_eq!(shortcut("Ctrl+Shift+Page_Down"), new("pagedown", &[Ctrl, Shift]));
        assert_eq!(shortcut(";;<Alt>plus"), new("+", &[Alt]));
        for none in ["m;<Alt>f:m;", "", "<Alt>f;<Alt>f;", "x;y;<Hyper>q"] {
            assert_eq!(shortcut(none), None, "{none:?}");
        }
    }

    #[test]
    fn a_notch_of_the_wheel_goes_as_far_in_lines_as_in_points() {
        let points = Range { now: 0.0, least: 0.0, most: 900.0, step: 45.0 };
        assert_eq!(Said::hidden(points, 100.0), 900.0);
        let lines = Range { now: 0.0, least: 0.0, most: 30.0, step: 1.0 };
        assert_eq!(Said::hidden(lines, 100.0), 1000.0, "ten notches for thirty lines");
    }

    #[test]
    fn places_in_a_text_are_counted_as_the_mac_counts_them() {
        let text = "a\u{1F600}b";
        assert_eq!((units(text, 2), units(text, 9)), (3, 4));
        assert_eq!((characters(text, 3), characters(text, 4), characters(text, 0)), (2, 3, 0));
    }
}
