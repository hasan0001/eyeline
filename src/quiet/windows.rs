//! The real apps of a Windows computer, through UI Automation: which window is meant, what is at a place in it, and what
//! a control does without the mouse and the keyboard. Windows sends no event to one app alone, so what a control does
//! not offer itself is left to the real ones.

use super::menu::Shortcut;
use super::uia::{self, Said, Way};
use super::{Facts, Fault, Kind, Point, Rect, Target, engine};
use crate::apps::{self, App, class, executable, frame, handle, windows};
use crate::hub::lock;
use crate::input::{Button, How, Modifier, STILL};
use crate::rank::{Rank, this_thread};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{E_ACCESSDENIED, HANDLE, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, SAFEARRAY};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{
    CF_UNICODETEXT, SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::{COMBOBOXINFO, EM_GETSEL, EM_REPLACESEL, EM_SETSEL, GetComboBoxInfo};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CB_GETCOUNT, CB_GETLBTEXT, CB_GETLBTEXTLEN, CB_SETCURSEL, CBN_SELCHANGE, CBN_SELENDOK, CBS_DROPDOWNLIST,
    DispatchMessageW, ES_MULTILINE, ES_PASSWORD, EVENT_SYSTEM_FOREGROUND, EnumChildWindows, GA_ROOT, GUITHREADINFO,
    GWL_STYLE, GetAncestor, GetDlgCtrlID, GetForegroundWindow, GetGUIThreadInfo, GetMenu, GetMenuItemCount,
    GetMenuItemID, GetMenuState, GetMenuStringW, GetMessageW, GetParent, GetSubMenu, GetWindowLongPtrW,
    GetWindowThreadProcessId, HMENU, IsIconic, IsWindow, IsWindowVisible, KillTimer, LBN_SELCHANGE, LBS_NOTIFY,
    MF_BYPOSITION, MF_DISABLED, MF_GRAYED, MSG, OBJID_CLIENT, PostMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
    SetTimer, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_COMMAND, WM_GETOBJECT, WM_GETTEXTLENGTH,
    WM_INITMENUPOPUP, WM_TIMER,
};
use windows::core::{BOOL, BSTR, Interface, Result as Asked};

/// How long an app may take for one answer.
const ANSWERS: u32 = 1000;
/// How long what an app said about a control stands for a question about the same moment.
const STILL_TRUE: Duration = Duration::from_millis(500);
/// How long an answer that came along with another one waits for somebody to ask for it. As long as a window is looked at.
const WAITS: Duration = Duration::from_secs(3);
/// How long a field in the background is the one that is meant.
const MEANS: Duration = Duration::from_secs(120);
/// Apps that draw their own controls. Everything they do not tell is found out at the place itself.
const CANVAS: [&str; 8] =
    ["photoshop", "afterfx", "illustrator", "adobe premiere pro", "resolve", "blender", "unity", "unrealeditor"];
/// How far one notch of the wheel moves most apps, where nothing is enlarged.
const NOTCH: f64 = 100.0;
/// A menu that is no list of commands could seem to have no end.
const ITEMS: i32 = 500;

/// The class of the window in which Windows opens the list of a box.
const BOX_LIST: &str = "ComboLBox";

/// The part of the style of a box that says which of three kinds it is.
const KINDS_OF_BOX: i32 = 3;
/// The most choices of a box that are told.
const CHOICES: usize = 60;

/// The window of a plain box that only lets one choose.
fn plain_box(node: &Node) -> Option<HWND> {
    let said = node.control().ok()?.lately().ok().filter(|said| said.picks)?;
    Some(HWND(said.window as *mut _)).filter(|window| !window.is_invalid())
}

/// What one can choose in a box, without opening it.
pub fn choices(node: &Node) -> Vec<String> {
    let Some(window) = plain_box(node) else { return Vec::new() };
    let count = send(window, CB_GETCOUNT, 0, 0).unwrap_or(0).clamp(0, CHOICES as isize) as usize;
    let one = |i: usize| {
        let length = send(window, CB_GETLBTEXTLEN, i, 0).ok().filter(|length| (0..4096).contains(length))?;
        // Room for more than was said, in case the box changes in between.
        let mut text = vec![0u16; length as usize + 256];
        let length = send(window, CB_GETLBTEXT, i, text.as_mut_ptr() as isize).ok().filter(|length| *length >= 0)?;
        Some(String::from_utf16_lossy(&text[..(length as usize).min(text.len())]))
    };
    (0..count).map_while(one).collect()
}

/// Choose one of them, by its place, as a person would who has opened the box.
pub fn choose(node: &Node, which: usize) -> Result<(), Fault> {
    let window = plain_box(node).ok_or(Fault::Gone)?;
    if send(window, CB_SETCURSEL, which, 0).map_err(fault)? < 0 {
        return Err(Fault::No("the box did not take that choice".into()));
    }
    tell_window(window, CBN_SELENDOK);
    tell_window(window, CBN_SELCHANGE);
    Ok(())
}

/// Tell the window that a control lies in what became of it, as the control does itself when a person uses it.
fn tell_window(control: HWND, what: u32) {
    let number = unsafe { GetDlgCtrlID(control) } as usize & 0xffff;
    if let Ok(to) = unsafe { GetParent(control) } {
        let _ = send(to, WM_COMMAND, number | (what as usize) << 16, control.0 as isize);
    }
}

/// The box that a list belongs to. The list does not say so, but the box does.
fn box_of(list: HWND) -> Option<HWND> {
    unsafe extern "system" fn keep(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: this is the pair below, which waits until all windows were gone through.
        let (list, found) = unsafe { &mut *(found.0 as *mut (HWND, Option<HWND>)) };
        let mut about = COMBOBOXINFO { cbSize: size_of::<COMBOBOXINFO>() as u32, ..COMBOBOXINFO::default() };
        let is_box = class(window).eq_ignore_ascii_case("ComboBox");
        if is_box && unsafe { GetComboBoxInfo(window, &mut about) }.is_ok() && about.hwndList == *list {
            *found = Some(window);
        }
        found.is_none().into()
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(list, Some(&mut pid)) };
    let mut found = (list, None);
    for window in windows().into_iter().filter(|window| window.pid == pid) {
        let _ = unsafe { EnumChildWindows(Some(handle(window.number)), Some(keep), LPARAM(&raw mut found as isize)) };
    }
    found.1
}

pub enum Value<'a> {
    Yes(bool),
    Text(&'a str),
    Number(f64),
    Range(usize, usize),
}

/// What is asked of every control at once. The value is left out: a password field would be read with the others.
const PROPERTIES: [UIA_PROPERTY_ID; 32] = [
    UIA_RuntimeIdPropertyId,
    UIA_ProcessIdPropertyId,
    UIA_ControlTypePropertyId,
    UIA_NamePropertyId,
    UIA_HelpTextPropertyId,
    UIA_ClassNamePropertyId,
    UIA_BoundingRectanglePropertyId,
    UIA_IsEnabledPropertyId,
    UIA_HasKeyboardFocusPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_FrameworkIdPropertyId,
    UIA_NativeWindowHandlePropertyId,
    UIA_AriaPropertiesPropertyId,
    UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsTogglePatternAvailablePropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_IsExpandCollapsePatternAvailablePropertyId,
    UIA_IsValuePatternAvailablePropertyId,
    UIA_IsRangeValuePatternAvailablePropertyId,
    UIA_IsScrollPatternAvailablePropertyId,
    UIA_IsScrollItemPatternAvailablePropertyId,
    UIA_IsTextPatternAvailablePropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_RangeValueIsReadOnlyPropertyId,
    UIA_RangeValueValuePropertyId,
    UIA_ScrollVerticallyScrollablePropertyId,
    UIA_ScrollHorizontallyScrollablePropertyId,
    UIA_LegacyIAccessibleDefaultActionPropertyId,
    UIA_IsLegacyIAccessiblePatternAvailablePropertyId,
];

/// UI Automation, and the questions that are asked again and again.
struct Uia {
    uia: IUIAutomation2,
    controls: IUIAutomationCondition,
    walker: IUIAutomationTreeWalker,
    /// Everything about one control.
    one: IUIAutomationCacheRequest,
    /// The same, and about everything right in it.
    family: IUIAutomationCacheRequest,
}

// SAFETY: every thread that asks is in the multithreaded apartment (see `use_objects`), where any of them may use what
// another one made. The threads for the shell are not, and never ask.
unsafe impl Send for Uia {}
unsafe impl Sync for Uia {}

static UIA: LazyLock<Asked<Uia>> = LazyLock::new(|| unsafe {
    apps::use_objects();
    let uia: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
    // Using a control in the background must not take the keyboard from the owner.
    uia.SetAutoSetFocus(false)?;
    uia.SetConnectionTimeout(ANSWERS)?;
    uia.SetTransactionTimeout(ANSWERS)?;
    let controls = uia.ControlViewCondition()?;
    let request = |scope| {
        let request = uia.CreateCacheRequest()?;
        for property in PROPERTIES {
            request.AddProperty(property)?;
        }
        request.SetTreeFilter(&controls)?;
        request.SetTreeScope(scope)?;
        Ok::<_, windows::core::Error>(request)
    };
    let one = request(TreeScope_Element)?;
    let family = request(TreeScope(TreeScope_Element.0 | TreeScope_Children.0))?;
    let walker = uia.ControlViewWalker()?;
    Ok(Uia { controls, walker, one, family, uia })
});

fn uia() -> Asked<&'static Uia> {
    UIA.as_ref().map_err(Clone::clone)
}

fn fault(e: windows::core::Error) -> Fault {
    let code = e.code().0 as u32;
    match code {
        // The control, or its whole program.
        UIA_E_ELEMENTNOTAVAILABLE | 0x8001_0108 | 0x8007_06BA | 0x8007_06BE => Fault::Gone,
        UIA_E_TIMEOUT | 0x8001_011F => Fault::Perhaps,
        UIA_E_ELEMENTNOTENABLED => Fault::No("it is greyed out".into()),
        _ if e.code() == E_ACCESSDENIED => Fault::No("Windows does not let other programs use it".into()),
        _ => Fault::No(format!("the app refused ({})", e.message())),
    }
}

/// One control of an app, or something that belongs to it and that Windows has no control for.
#[derive(Clone)]
pub enum Node {
    Control(Arc<Control>),
    /// The scroll bar of an area.
    Bar {
        of: Arc<Control>,
        across: bool,
    },
    /// All that an area holds, of which it shows a part.
    Inside(Arc<Control>),
    /// The menus of a window, or with a place one item of them.
    Menu {
        window: i64,
        menu: isize,
        item: Option<i32>,
    },
}

pub struct Control {
    element: IUIAutomationElement,
    /// What makes it another one than every other.
    id: Vec<i32>,
    read: Mutex<Read>,
}

/// What a control said, and when.
struct Read {
    said: Said,
    at: Instant,
    /// Whether somebody has had it. The next one who asks wants to know how it is by then.
    told: bool,
    inside: Option<Vec<Node>>,
}

// SAFETY: as for `Uia`.
unsafe impl Send for Control {}
unsafe impl Sync for Control {}

impl PartialEq for Node {
    fn eq(&self, other: &Node) -> bool {
        match (self, other) {
            (Node::Control(a), Node::Control(b)) => a.id == b.id && !a.id.is_empty(),
            (Node::Bar { of: a, across }, Node::Bar { of: b, across: other }) => a.id == b.id && across == other,
            (Node::Inside(a), Node::Inside(b)) => a.id == b.id,
            (Node::Menu { menu: a, item, .. }, Node::Menu { menu: b, item: other, .. }) => a == b && item == other,
            _ => false,
        }
    }
}

fn style(window: HWND) -> i32 {
    unsafe { GetWindowLongPtrW(window, GWL_STYLE) as i32 }
}

/// The numbers in a list that Windows gave away.
fn numbers(list: *mut SAFEARRAY) -> Vec<i32> {
    if list.is_null() {
        return Vec::new();
    }
    let read = || unsafe {
        let (from, to) = (SafeArrayGetLBound(list, 1)?, SafeArrayGetUBound(list, 1)?);
        (from..=to)
            .map(|i| {
                let mut n = 0i32;
                SafeArrayGetElement(list, &i, (&raw mut n).cast()).map(|()| n)
            })
            .collect::<Asked<Vec<i32>>>()
    };
    let numbers = read().unwrap_or_default();
    let _ = unsafe { SafeArrayDestroy(list) };
    numbers
}

/// The text in an answer, if it is one.
fn words(answer: &VARIANT) -> Option<String> {
    // SAFETY: the kind says which of the fields is the one that was filled in.
    unsafe {
        let answer = &answer.Anonymous.Anonymous;
        (answer.vt == VT_BSTR).then(|| answer.Anonymous.bstrVal.to_string())
    }
}

/// What was asked of a control in a cache request, as `Said` has it.
fn said(element: &IUIAutomationElement) -> Said {
    let value = |id| unsafe { element.GetCachedPropertyValue(id) }.ok();
    let yes = |id| value(id).and_then(|v: VARIANT| bool::try_from(&v).ok()).unwrap_or(false);
    let number = |id| value(id).and_then(|v: VARIANT| i32::try_from(&v).ok());
    let text = |id| value(id).as_ref().and_then(words).unwrap_or_default();
    let password = yes(UIA_IsPasswordPropertyId);
    let window = unsafe { element.CachedNativeWindowHandle() }.unwrap_or_default();
    let style = if window.is_invalid() { 0 } else { style(window) };
    let class = text(UIA_ClassNamePropertyId).to_lowercase();
    let is_edit = !window.is_invalid()
        && ["edit", "richedit", "windowsforms10.edit", "windowsforms10.richedit"].iter().any(|c| class.starts_with(c));
    let has = |pattern, value: UIA_PROPERTY_ID| yes(pattern).then(|| number(value)).flatten();
    let writes = yes(UIA_IsValuePatternAvailablePropertyId).then(|| !yes(UIA_ValueIsReadOnlyPropertyId));
    let scrolls = yes(UIA_IsScrollPatternAvailablePropertyId);
    let ranges = yes(UIA_IsRangeValuePatternAvailablePropertyId);
    let mut said = Said {
        kind: unsafe { element.CachedControlType() }.map_or(0, |kind| kind.0),
        name: text(UIA_NamePropertyId),
        help: text(UIA_HelpTextPropertyId),
        value: None,
        frame: unsafe { element.CachedBoundingRectangle() }.map(apps::rect).unwrap_or_default(),
        enabled: yes(UIA_IsEnabledPropertyId),
        focused: yes(UIA_HasKeyboardFocusPropertyId),
        password: password || is_edit && style & ES_PASSWORD != 0,
        framework: text(UIA_FrameworkIdPropertyId),
        window: window.0 as isize,
        many_lines: is_edit && style & ES_MULTILINE != 0
            || text(UIA_AriaPropertiesPropertyId).contains("multiline=true"),
        inserts: is_edit && writes != Some(false),
        picks: class.contains("combobox") && style & KINDS_OF_BOX == CBS_DROPDOWNLIST,
        invokes: yes(UIA_IsInvokePatternAvailablePropertyId),
        on: has(UIA_IsTogglePatternAvailablePropertyId, UIA_ToggleToggleStatePropertyId),
        chosen: yes(UIA_IsSelectionItemPatternAvailablePropertyId).then(|| yes(UIA_SelectionItemIsSelectedPropertyId)),
        open: has(UIA_IsExpandCollapsePatternAvailablePropertyId, UIA_ExpandCollapseExpandCollapseStatePropertyId),
        writes,
        number: value(UIA_RangeValueValuePropertyId).filter(|_| ranges).and_then(|v| f64::try_from(&v).ok()),
        slides: ranges && !yes(UIA_RangeValueIsReadOnlyPropertyId),
        scrolls_down: scrolls && yes(UIA_ScrollVerticallyScrollablePropertyId),
        scrolls_across: scrolls && yes(UIA_ScrollHorizontallyScrollablePropertyId),
        comes_into_view: yes(UIA_IsScrollItemPatternAvailablePropertyId),
        tells_text: yes(UIA_IsTextPatternAvailablePropertyId),
        acts: yes(UIA_IsLegacyIAccessiblePatternAvailablePropertyId)
            && !text(UIA_LegacyIAccessibleDefaultActionPropertyId).is_empty(),
    };
    // A browser that tells of its page in the older way does not say who it is.
    if said.kind == uia::DOCUMENT && matches!(said.framework.as_str(), "" | "Win32") && !is_edit {
        let pid = number(UIA_ProcessIdPropertyId).unwrap_or_default() as u32;
        if executable(pid).is_some_and(|program| engine::of(&program).is_web()) {
            said.framework = "Chrome".into();
        }
    }
    if writes.is_some() && said.has_text() {
        let text = unsafe { element.GetCurrentPropertyValue(UIA_ValueValuePropertyId) };
        said.value = text.ok().as_ref().and_then(words);
    }
    said
}

impl Control {
    /// From an element that was asked for together with everything about it.
    fn new(element: IUIAutomationElement) -> Control {
        let id = unsafe { element.GetRuntimeId() }.map(numbers).unwrap_or_default();
        let read = Read { said: said(&element), at: Instant::now(), told: false, inside: None };
        Control { element, id, read: Mutex::new(read) }
    }

    fn ask(&self) -> Asked<Said> {
        let now = said(&unsafe { self.element.BuildUpdatedCache(&uia()?.one) }?);
        *lock(&self.read) = Read { said: now.clone(), at: Instant::now(), told: true, inside: None };
        Ok(now)
    }

    /// How it is now.
    fn now(&self) -> Asked<Said> {
        let mut read = lock(&self.read);
        if !read.told && read.at.elapsed() < WAITS {
            read.told = true;
            return Ok(read.said.clone());
        }
        drop(read);
        self.ask()
    }

    /// How it was a moment ago, for more questions about what was just seen.
    fn lately(&self) -> Asked<Said> {
        let read = lock(&self.read);
        if read.at.elapsed() < STILL_TRUE {
            return Ok(read.said.clone());
        }
        drop(read);
        self.ask()
    }

    fn pattern<T: Interface>(&self, which: UIA_PATTERN_ID) -> Asked<T> {
        unsafe { self.element.GetCurrentPatternAs(which) }
    }

    fn act(&self, way: Way) -> Asked<()> {
        unsafe {
            match way {
                Way::Invoke => self.pattern::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke(),
                Way::Toggle => self.pattern::<IUIAutomationTogglePattern>(UIA_TogglePatternId)?.Toggle(),
                Way::Select => self.pattern::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)?.Select(),
                Way::Expand => {
                    self.pattern::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)?.Expand()
                }
                Way::Collapse => {
                    self.pattern::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)?.Collapse()
                }
                Way::Default => self
                    .pattern::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId)?
                    .DoDefaultAction(),
                Way::IntoView => {
                    self.pattern::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId)?.ScrollIntoView()
                }
            }
        }
    }

    fn scroll(&self) -> Asked<IUIAutomationScrollPattern> {
        self.pattern(UIA_ScrollPatternId)
    }

    fn range(&self) -> Asked<IUIAutomationRangeValuePattern> {
        self.pattern(UIA_RangeValuePatternId)
    }

    /// The window of a plain text field of Windows, which takes text at its cursor.
    fn edit(&self) -> Option<HWND> {
        let said = self.lately().ok().filter(|said| said.inserts && !said.password)?;
        let window = unsafe { self.element.CurrentNativeWindowHandle() }.ok()?;
        (said.enabled && !window.is_invalid()).then_some(window)
    }

    /// The text around the cursor, never of a password field.
    fn text(&self) -> Option<IUIAutomationTextPattern> {
        let said = self.lately().ok()?;
        if said.password || !said.tells_text { None } else { self.pattern(UIA_TextPatternId).ok() }
    }

    fn selected(&self) -> Option<IUIAutomationTextRange> {
        unsafe { self.text()?.GetSelection().ok()?.GetElement(0) }.ok()
    }

    /// Where the selected text begins and how long it is, in the units of UTF-16.
    fn selection(&self) -> Option<(usize, usize)> {
        if let Some(window) = self.edit() {
            let both = send(window, EM_GETSEL, 0, 0).ok()? as u32;
            let (from, to) = ((both & 0xffff) as usize, (both >> 16) as usize);
            // One half cannot say more than this.
            return (from < 0xffff && to < 0xffff).then(|| (from, to.saturating_sub(from)));
        }
        let chosen = self.selected()?;
        let before = unsafe {
            let before = self.text()?.DocumentRange().ok()?;
            before.MoveEndpointByRange(TextPatternRangeEndpoint_End, &chosen, TextPatternRangeEndpoint_Start).ok()?;
            before.GetText(-1).ok()?
        };
        Some((before.len(), unsafe { chosen.GetText(-1) }.ok()?.len()))
    }

    fn select(&self, from: usize, length: usize) -> Asked<()> {
        if let Some(window) = self.edit() {
            return send(window, EM_SETSEL, from, (from + length) as isize).map(|_| ());
        }
        let missing = || windows::core::Error::from_hresult(E_ACCESSDENIED);
        unsafe {
            let part = self.text().ok_or_else(missing)?.DocumentRange()?;
            let all = part.GetText(-1)?.len();
            if from > 0 || length < all {
                part.MoveEndpointByRange(TextPatternRangeEndpoint_End, &part.Clone()?, TextPatternRangeEndpoint_Start)?;
                part.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, (from + length) as i32)?;
                part.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, from as i32)?;
            }
            part.Select()
        }
    }

    fn length(&self) -> Option<usize> {
        if let Some(window) = self.edit() {
            return send(window, WM_GETTEXTLENGTH, 0, 0).ok().map(|length| length as usize);
        }
        if let Some(text) = self.text() {
            return Some(unsafe { text.DocumentRange().ok()?.GetText(-1) }.ok()?.len());
        }
        Some(self.now().ok()?.value?.encode_utf16().count())
    }
}

/// Tell a window something and wait for its answer, but not for ever.
fn send(window: HWND, message: u32, first: usize, second: isize) -> Asked<isize> {
    let mut answer = 0usize;
    let (first, second) = (WPARAM(first), LPARAM(second));
    let sent = unsafe {
        SendMessageTimeoutW(window, message, first, second, SMTO_ABORTIFHUNG, ANSWERS, Some(&raw mut answer))
    };
    if sent.0 == 0 {
        Err(windows::core::Error::from_hresult(windows::core::HRESULT(UIA_E_TIMEOUT as i32)))
    } else {
        Ok(answer as isize)
    }
}

/// The field that was chosen last in each app in the background. What is typed there goes to it, and so do the keys once
/// the app is in front. Several agents can work at a time, each in an app of its own.
static MEANT: Mutex<Fields> = Mutex::new(Fields { all: Vec::new(), watched: false });

struct Fields {
    all: Vec<Meant>,
    /// Somebody hears of apps that come to the front.
    watched: bool,
}

struct Meant {
    pid: u32,
    /// None once it is gone, or once the person has gone to that app themselves. The agent still believes that it is
    /// chosen, so nothing is typed there until it chooses again.
    node: Option<Node>,
    /// The window that it lies in, or none if that is not known.
    window: isize,
    since: Instant,
}

enum Choice {
    /// Nobody has chosen a field there, or too long ago.
    Nothing,
    /// The one that was chosen is not valid any more.
    Lost,
    On(Node),
}

fn choice(pid: u32) -> Choice {
    let known = |m: &&Meant| m.pid == pid && m.since.elapsed() < MEANS;
    let found = lock(&MEANT).all.iter().find(known).map(|m| (m.node.clone(), m.window, m.since));
    let Some((node, window, since)) = found else { return Choice::Nothing };
    let Some(node) = node else { return Choice::Lost };
    // A window that is only put away still counts as visible.
    let is_open = window == 0 || unsafe { IsWindowVisible(HWND(window as *mut _)) }.as_bool();
    let told = node.control().and_then(|control| control.lately().map_err(fault));
    // One that does not answer now can still be there.
    if is_open && !matches!(told, Err(Fault::Gone)) {
        return Choice::On(node);
    }
    lock(&MEANT).all.iter_mut().filter(|m| m.pid == pid && m.since == since).for_each(|m| m.node = None);
    Choice::Lost
}

fn meant(pid: u32) -> Option<Node> {
    match choice(pid) {
        Choice::On(node) => Some(node),
        Choice::Nothing | Choice::Lost => None,
    }
}

fn forget_in(pid: u32) {
    lock(&MEANT).all.retain(|m| m.pid != pid && m.since.elapsed() < MEANS);
}

/// Remember a field, and hear from now on whether the person goes to its app.
fn remember(pid: u32, node: Node) {
    // Many controls have no window of their own, but something around them has.
    let around = std::iter::successors(Some(node.clone()), Node::parent).take(60);
    let own = |node: Node| node.control().ok()?.lately().ok().map(|said| said.window).filter(|window| *window != 0);
    let window = around.filter_map(own).next().map_or(0, |window| {
        let outermost = unsafe { GetAncestor(HWND(window as *mut _), GA_ROOT) };
        outermost.0 as isize
    });
    let mut fields = lock(&MEANT);
    fields.all.retain(|m| m.pid != pid && m.since.elapsed() < MEANS);
    fields.all.push(Meant { pid, node: Some(node), window, since: Instant::now() });
    if !fields.watched {
        fields.watched = std::thread::Builder::new().name("fields".into()).spawn(watch).is_ok();
    }
}

/// Windows tells which app comes to the front, on the thread that has asked for it. Nobody asks while no field is
/// remembered.
fn watch() {
    let (event, flags) = (EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    let hook = unsafe { SetWinEventHook(event, event, None, Some(on_front), 0, 0, flags) };
    if hook.is_invalid() {
        crate::trace(|| "Windows does not tell which app comes to the front".into());
    }
    let timer = unsafe { SetTimer(None, 0, MEANS.as_millis() as u32 / 4, None) };
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if message.message == WM_TIMER {
            let mut fields = lock(&MEANT);
            fields.all.retain(|m| m.since.elapsed() < MEANS);
            if fields.all.is_empty() {
                fields.watched = false;
                break;
            }
        }
        unsafe { DispatchMessageW(&message) };
    }
    unsafe {
        let _ = KillTimer(None, timer);
        let _ = UnhookWinEvent(hook);
    }
}

/// An app has come to the front. If the person's hands were at work just now, they brought it there, and from then on they
/// decide what has its keyboard: Windows does not say what they press in it. The agent brings an app forward only once
/// their hands were still for longer.
unsafe extern "system" fn on_front(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let Some(pid) = front_pid() else { return };
    if lock(&MEANT).all.iter().any(|m| m.pid == pid) && apps::hands_off() < STILL {
        lock(&MEANT).all.iter_mut().filter(|m| m.pid == pid).for_each(|m| m.node = None);
    }
}

/// The program in front, by the number of its process.
fn front_pid() -> Option<u32> {
    apps::keyboard_target().ok().map(|app| app.pid)
}

impl Node {
    fn of(element: Asked<IUIAutomationElement>) -> Option<Node> {
        Some(Node::Control(Arc::new(Control::new(element.ok()?))))
    }

    pub fn window(window: HWND) -> Option<Node> {
        let uia = uia().ok()?;
        Node::of(unsafe { uia.uia.ElementFromHandleBuildCache(window, &uia.one) })
    }

    fn control(&self) -> Result<&Control, Fault> {
        match self {
            Node::Control(control) => Ok(control),
            _ => Err(Fault::No("only a control does that".into())),
        }
    }

    pub fn facts(&self) -> Result<Facts, Fault> {
        match self {
            Node::Control(control) => {
                let mut facts = control.now().map_err(fault)?.facts();
                let of = lock(&MEANT).all.iter().find(|m| m.node.as_ref() == Some(self)).map(|m| m.pid);
                facts.focused |= of.is_some_and(|pid| meant(pid).as_ref() == Some(self));
                Ok(facts)
            }
            Node::Bar { of, .. } => {
                let frame = of.lately().map_err(fault)?.frame;
                Ok(Facts { role: "AXScrollBar".into(), enabled: true, frame, ..Facts::default() })
            }
            Node::Inside(_) => {
                Ok(Facts { role: "AXGroup".into(), frame: self.frame().unwrap_or_default(), ..Facts::default() })
            }
            Node::Menu { item: None, .. } => Ok(Facts { role: "AXMenuBar".into(), ..Facts::default() }),
            Node::Menu { .. } => {
                let label = self.words().unwrap_or_default().split('\t').next().unwrap_or_default().replace('&', "");
                Ok(Facts { role: "AXMenuItem".into(), label, enabled: self.is("AXEnabled"), ..Facts::default() })
            }
        }
    }

    pub fn parent(&self) -> Option<Node> {
        match self {
            Node::Control(control) => {
                let uia = uia().ok()?;
                let above = Node::of(unsafe { uia.walker.GetParentElementBuildCache(&control.element, &uia.one) })?;
                // The desktop is the parent of every window.
                let Node::Control(found) = &above else { return None };
                let is_desktop = unsafe { uia.uia.GetRootElement() }.is_ok_and(|root| {
                    unsafe { uia.uia.CompareElements(&root, &found.element) }.is_ok_and(|b| b.as_bool())
                });
                (!is_desktop).then_some(above)
            }
            Node::Bar { of, .. } | Node::Inside(of) => Some(Node::Control(of.clone())),
            Node::Menu { .. } => None,
        }
    }

    /// What lies right in it. `_role` is for systems that name the children of some controls in a way of their own.
    pub fn children(&self, _role: &str) -> Vec<Node> {
        match self {
            Node::Control(control) => control.children().unwrap_or_default(),
            Node::Menu { window, menu, item } => {
                let menu = HMENU(*menu as *mut _);
                let menu = item.map_or(menu, |item| unsafe { GetSubMenu(menu, item) });
                if let Some(item) = item
                    && !menu.is_invalid()
                {
                    // Many apps decide only now which of their commands are greyed out.
                    let _ = send(handle(*window), WM_INITMENUPOPUP, menu.0 as usize, *item as isize);
                }
                let items = unsafe { GetMenuItemCount(Some(menu)) }.clamp(0, ITEMS);
                let of = |item| Node::Menu { window: *window, menu: menu.0 as isize, item: Some(item) };
                (0..items).map(of).collect()
            }
            _ => Vec::new(),
        }
    }

    pub fn element(&self, name: &str) -> Result<Node, i32> {
        let Node::Control(control) = self else { return Err(0) };
        let said = control.lately().map_err(|e| e.code().0)?;
        let across = name == "AXHorizontalScrollBar";
        let scrolls = if across { said.scrolls_across } else { said.scrolls_down && name == "AXVerticalScrollBar" };
        if scrolls { Ok(Node::Bar { of: control.clone(), across }) } else { Err(0) }
    }

    pub fn elements(&self, name: &str) -> Vec<Node> {
        match self {
            Node::Control(control) if name == "AXContents" => vec![Node::Inside(control.clone())],
            _ => Vec::new(),
        }
    }

    pub fn frame(&self) -> Option<Rect> {
        match self {
            Node::Control(control) => Some(control.lately().ok()?.frame).filter(|frame| *frame != Rect::default()),
            Node::Inside(area) => {
                let (frame, scroll) = (area.lately().ok()?.frame, area.scroll().ok()?);
                let shown = |percent: Asked<f64>| (percent.unwrap_or(100.0) / 100.0).clamp(0.001, 1.0);
                let (w, h) = unsafe { (scroll.CurrentHorizontalViewSize(), scroll.CurrentVerticalViewSize()) };
                Some(Rect { w: frame.w / shown(w), h: frame.h / shown(h), ..frame })
            }
            Node::Bar { of, .. } => Some(of.lately().ok()?.frame),
            Node::Menu { .. } => None,
        }
    }

    pub fn is(&self, name: &str) -> bool {
        match (self, name) {
            (Node::Bar { .. }, "AXEnabled") => true,
            (Node::Menu { menu, item: Some(item), .. }, "AXEnabled") => {
                let state = unsafe { GetMenuState(HMENU(*menu as *mut _), *item as u32, MF_BYPOSITION) };
                state & (MF_GRAYED.0 | MF_DISABLED.0) == 0
            }
            _ => self.facts().is_ok_and(|facts| match name {
                "AXFocused" => facts.focused,
                "AXSelected" => facts.selected,
                "AXEnabled" => facts.enabled,
                _ => false,
            }),
        }
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        match (self, name) {
            (Node::Bar { of, across }, "AXValue") => {
                let scroll = of.scroll().ok()?;
                let percent = unsafe {
                    if *across {
                        scroll.CurrentHorizontalScrollPercent()
                    } else {
                        scroll.CurrentVerticalScrollPercent()
                    }
                };
                percent.ok().filter(|percent| *percent >= 0.0).map(|percent| percent / 100.0)
            }
            (Node::Control(control), "AXNumberOfCharacters") => control.length().map(|n| n as f64),
            (Node::Control(control), _) => {
                let range = control.range().ok()?;
                match name {
                    "AXValue" => unsafe { range.CurrentValue() }.ok(),
                    "AXMinValue" => unsafe { range.CurrentMinimum() }.ok(),
                    "AXMaxValue" => unsafe { range.CurrentMaximum() }.ok(),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub fn text(&self, name: &str) -> Option<String> {
        let control = self.control().ok()?;
        match name {
            "AXValue" => control.now().ok()?.value,
            "AXSelectedText" => Some(unsafe { control.selected()?.GetText(-1) }.ok()?.to_string()),
            _ => None,
        }
    }

    pub fn range(&self, name: &str) -> Option<(usize, usize)> {
        if name == "AXSelectedTextRange" { self.control().ok()?.selection() } else { None }
    }

    pub fn can(&self, action: &str) -> bool {
        match self {
            Node::Control(control) => control.lately().is_ok_and(|said| said.way(action).is_some()),
            Node::Menu { item, .. } => item.is_some() && action == "AXPress",
            _ => false,
        }
    }

    pub fn settable(&self, name: &str) -> bool {
        match self {
            Node::Control(control) => control.lately().is_ok_and(|said| said.settable(name)),
            Node::Bar { .. } => name == "AXValue",
            _ => false,
        }
    }

    pub fn set(&self, name: &str, value: Value) -> Result<(), Fault> {
        if let Node::Bar { of, across } = self {
            let Value::Number(to) = value else { return Err(Fault::No("a scroll bar has a number".into())) };
            let to = to.clamp(0.0, 1.0) * 100.0;
            let stay = UIA_ScrollPatternNoScroll;
            let (h, v) = if *across { (to, stay) } else { (stay, to) };
            return of.scroll().and_then(|scroll| unsafe { scroll.SetScrollPercent(h, v) }).map_err(fault);
        }
        let control = self.control()?;
        // Asked anew, so that nothing is written into a field that has become one for a password.
        let said = control.ask().map_err(fault)?;
        if said.password && name != "AXFocused" {
            return Err(Fault::No(super::SECRET.into()));
        }
        match (name, value) {
            ("AXFocused", Value::Yes(true)) => self.focus(&said),
            ("AXSelected", Value::Yes(true)) => {
                control.act(Way::Select).map_err(fault)?;
                self.tell_of_choice();
                Ok(())
            }
            ("AXSelectedText", Value::Text(text)) => {
                let window = control.edit().ok_or_else(|| Fault::No("it takes no text at its cursor".into()))?;
                // In a field of Windows a line ends with both of these.
                let text = apps::wide(text.replace("\r\n", "\n").replace('\n', "\r\n"));
                send(window, EM_REPLACESEL, 1, text.as_ptr() as isize).map(|_| ()).map_err(fault)
            }
            ("AXSelectedTextRange", Value::Range(from, length)) => control.select(from, length).map_err(fault),
            ("AXValue", Value::Text(text)) => {
                let field: Asked<IUIAutomationValuePattern> = control.pattern(UIA_ValuePatternId);
                field.and_then(|field| unsafe { field.SetValue(&BSTR::from(text)) }).map_err(fault)
            }
            ("AXValue", Value::Number(to)) => {
                control.range().and_then(|range| unsafe { range.SetValue(to) }).map_err(fault)
            }
            _ => Err(Fault::No(format!("nobody can set {name} here"))),
        }
    }

    /// The plain lists of Windows tell their window of a choice only if a person made it. Without that nothing would come
    /// of it, so it is told here.
    fn tell_of_choice(&self) {
        let window_of = |node: &Node| {
            let window = unsafe { node.control().ok()?.element.CurrentNativeWindowHandle() }.ok()?;
            (!window.is_invalid()).then_some(window)
        };
        let Some(list) = self.parent() else { return };
        let (from, what) = match window_of(&list).map(|window| (class(window).to_lowercase(), window)) {
            Some((name, window)) if name == "listbox" && style(window) & LBS_NOTIFY != 0 => (window, LBN_SELCHANGE),
            // The list of a box that opens belongs to the box.
            Some((name, window)) if name.eq_ignore_ascii_case(BOX_LIST) => match box_of(window) {
                Some(window) => (window, CBN_SELCHANGE),
                None => return,
            },
            _ => return,
        };
        tell_window(from, what);
    }

    /// In front, a field gets the keyboard. In the background Windows gives it to nobody, so the field is remembered.
    fn focus(&self, said: &Said) -> Result<(), Fault> {
        let control = self.control()?;
        let pid = unsafe { control.element.CurrentProcessId() }.map_err(fault)? as u32;
        if front_pid() == Some(pid) {
            forget_in(pid);
            return unsafe { control.element.SetFocus() }.map_err(fault);
        }
        if !said.settable("AXFocused") {
            return Err(Fault::No("only an app in front gives its keyboard to a field like this".into()));
        }
        remember(pid, self.clone());
        Ok(())
    }

    pub fn perform(&self, action: &str) -> Result<(), Fault> {
        if let Node::Menu { window, menu, item: Some(item) } = self {
            let command = unsafe { GetMenuItemID(HMENU(*menu as *mut _), *item) };
            if command == 0 || command == u32::MAX {
                return Err(Fault::No("that item has no command of its own".into()));
            }
            let command = WPARAM(command as usize & 0xffff);
            return unsafe { PostMessageW(Some(handle(*window)), WM_COMMAND, command, LPARAM(0)) }.map_err(fault);
        }
        let control = self.control()?;
        // Asked anew: whether it is opened or closed depends on how it is now.
        let said = control.ask().map_err(fault)?;
        let way = said.way(action).ok_or_else(|| Fault::No("it does nothing of the kind".into()))?;
        control.act(way).map_err(fault)
    }

    pub fn hash(&self) -> usize {
        let of = |id: &[i32]| id.iter().fold(17usize, |all, n| all.wrapping_mul(31).wrapping_add(*n as usize));
        match self {
            Node::Control(control) | Node::Bar { of: control, .. } | Node::Inside(control) => of(&control.id),
            Node::Menu { menu, item, .. } => *menu as usize ^ item.unwrap_or(-1) as usize,
        }
    }

    /// The text of a menu item, with its keys.
    fn words(&self) -> Option<String> {
        let Node::Menu { menu, item: Some(item), .. } = self else { return None };
        let mut text = [0u16; 256];
        let menu = HMENU(*menu as *mut _);
        let length = unsafe { GetMenuStringW(menu, *item as u32, Some(&mut text), MF_BYPOSITION) };
        (length > 0).then(|| String::from_utf16_lossy(&text[..length as usize]))
    }

    /// The keys of a menu item, if it has any and works in the background.
    pub fn shortcut(&self) -> Option<Shortcut> {
        uia::shortcut(&self.words()?).filter(|keys| !super::needs_keyboard(keys))
    }
}

impl Control {
    fn children(&self) -> Asked<Vec<Node>> {
        let (mut all, said) = (self.named_children()?, lock(&self.read).said.clone());
        if said.is_windows_own_box() {
            let pid = |window| apps::pid_of(HWND(window as *mut _));
            all.retain(|child| {
                let Node::Control(child) = child else { return true };
                let child = lock(&child.read).said.clone();
                // Another app may have a list open too.
                said.holds(&child) && (child.window == 0 || pid(child.window) == pid(said.window))
            });
        }
        Ok(all)
    }

    /// All that Windows says lies in this one.
    fn named_children(&self) -> Asked<Vec<Node>> {
        let mut read = lock(&self.read);
        if read.said.is_leaf() {
            return Ok(Vec::new());
        }
        if let Some(inside) = read.inside.take()
            && read.at.elapsed() < WAITS
        {
            return Ok(inside);
        }
        drop(read);
        let uia = uia()?;
        let found = unsafe { self.element.FindAllBuildCache(TreeScope_Children, &uia.controls, &uia.family) }?;
        Ok(all(&found)
            .into_iter()
            .map(|element| {
                // What lies in this one came along, so that nobody has to ask for it.
                let inside = unsafe { element.GetCachedChildren() }.map(|found| all(&found)).unwrap_or_default();
                let inside = inside.into_iter().map(|part| Node::Control(Arc::new(Control::new(part)))).collect();
                let control = Control::new(element);
                lock(&control.read).inside = Some(inside);
                Node::Control(Arc::new(control))
            })
            .collect())
    }
}

fn all(found: &IUIAutomationElementArray) -> Vec<IUIAutomationElement> {
    let count = unsafe { found.Length() }.unwrap_or(0);
    (0..count).filter_map(|i| unsafe { found.GetElement(i) }.ok()).collect()
}

/// Whether an event can be sent to one app alone, wherever the keyboard and the pointer are.
pub fn posts() -> bool {
    false
}

/// The key that goes with letters for commands such as Copy.
pub fn command() -> Modifier {
    Modifier::Ctrl
}

/// The app that shows folders.
pub fn files() -> &'static str {
    "File Explorer"
}

/// How many menus of an app come before its own.
pub fn system_menus() -> usize {
    0
}

/// Whether a control with this role can have a scroll bar.
pub fn may_scroll(role: &str) -> bool {
    matches!(
        role,
        "AXScrollArea" | "AXList" | "AXTable" | "AXOutline" | "AXWebArea" | "AXTextArea" | "AXGroup" | "AXTabGroup"
    )
}

/// How far one step of a scroll goes in this area.
pub fn step(area: Rect) -> f64 {
    let (x, y) = area.middle();
    let (mut across, mut down) = (96, 96);
    unsafe {
        let display = MonitorFromPoint(POINT { x: x as i32, y: y as i32 }, MONITOR_DEFAULTTONEAREST);
        let _ = GetDpiForMonitor(display, MDT_EFFECTIVE_DPI, &mut across, &mut down);
    }
    NOTCH * f64::from(down.max(96)) / 96.0
}

/// The field that was meant while this app was in the background gets the keyboard, now that the app is in front. False
/// if it does not take it, if it is not valid any more, or if no key reaches this app.
pub fn settle(pid: u32) -> bool {
    if apps::is_out_of_reach(pid) {
        return false;
    }
    let node = match choice(pid) {
        Choice::On(node) => node,
        Choice::Nothing => return true,
        Choice::Lost => return false,
    };
    forget_in(pid);
    let Ok(control) = node.control() else { return true };
    if unsafe { control.element.SetFocus() }.is_err() {
        return false;
    }
    let began = Instant::now();
    while began.elapsed() < Duration::from_millis(300) {
        if focused(pid).as_ref() == Some(&node) || control.ask().is_ok_and(|said| said.focused) {
            return true;
        }
        sleep(Duration::from_millis(10));
    }
    false
}

/// The real mouse presses where the pointer is. In that app the keys go there from now on.
pub fn forget() {
    let there = pointer().and_then(|(x, y)| apps::at(x, y).ok()).map(|hit| hit.app.pid);
    match there {
        Some(pid) => forget_in(pid),
        None => lock(&MEANT).all.clear(),
    }
}

/// Whether this is a box that is open, with its list inside.
pub fn is_open_box(node: &Node) -> bool {
    node.control().is_ok_and(|control| control.lately().is_ok_and(|said| said.is_open()))
}

/// Whether Windows lets this program use an app, or what the person has to know.
pub fn may_use(app: &App) -> Result<(), String> {
    if apps::is_out_of_reach(app.pid) { Err(apps::out_of_reach(app)) } else { Ok(()) }
}

pub fn may_look() -> Result<(), String> {
    uia().map(|_| ()).map_err(|e| format!("Windows does not tell what the apps show ({})", e.message()))
}

/// The window that an app works in, or would work in if it were in front.
fn main_window(pid: u32) -> Option<apps::Window> {
    let of_app: Vec<_> = windows().into_iter().filter(|w| w.pid == pid && !w.is_shell).collect();
    let front = unsafe { GetForegroundWindow() }.0 as isize as i64;
    let is_open = |w: &&apps::Window| !unsafe { IsIconic(handle(w.number)) }.as_bool();
    let found = of_app.iter().find(|w| w.number == front).or_else(|| of_app.iter().find(is_open));
    found.or_else(|| of_app.first()).cloned()
}

/// The window of `app` that lies uppermost at a place, or without a place the one it works in.
pub fn target(app: &App, at: Option<Point>, kind: Kind) -> Result<Target, String> {
    let of = |window: i64, frame| Target { app: app.clone(), window, frame, kind };
    if let Some(at) = at {
        let there = windows().into_iter().find(|w| w.pid == app.pid && w.frame.has(at));
        let there = there.ok_or_else(|| format!("{} has no window at that point", app.name))?;
        return Ok(of(there.number, there.frame));
    }
    Ok(main_window(app.pid).map_or(of(0, Rect::default()), |w| of(w.number, w.frame)))
}

/// The window that a listed control lies in, where it is now.
pub fn target_of(_node: &Node, listed: &Target) -> Option<Target> {
    Some(Target { frame: window_frame(listed.window)?, ..listed.clone() })
}

pub fn key_window(pid: u32) -> Option<Rect> {
    main_window(pid).map(|window| window.frame)
}

pub fn window_of(target: &Target) -> Option<Node> {
    if target.window == 0 { None } else { Node::window(handle(target.window)) }
}

/// How a window was put away, if it was.
pub fn put_away(target: &Target) -> Option<&'static str> {
    let window = handle(target.window);
    if unsafe { IsIconic(window) }.as_bool() {
        Some("minimised")
    } else {
        (!unsafe { IsWindowVisible(window) }.as_bool()).then_some("hidden")
    }
}

pub fn window_frame(number: i64) -> Option<Rect> {
    let window = handle(number);
    if unsafe { IsWindow(Some(window)) }.as_bool() { frame(window) } else { None }
}

/// Where the owner's pointer is.
pub fn pointer() -> Option<Point> {
    apps::pointer().map(|(x, y)| (f64::from(x), f64::from(y)))
}

/// The control at a place in this very window, whatever covers it.
pub fn hit(target: &Target, at: Point) -> Option<Node> {
    let uia = uia().ok()?;
    if apps::window_at(at.0, at.1) == Some(handle(target.window)) {
        let point = POINT { x: at.0.round() as i32, y: at.1.round() as i32 };
        if let Some(node) = Node::of(unsafe { uia.uia.ElementFromPointBuildCache(point, &uia.one) }) {
            return Some(node);
        }
    }
    // Something lies over it, so the way there is from the window down.
    let mut here = window_of(target)?;
    for _ in 0..40 {
        let size = |node: &Node| node.frame().map_or(f64::MAX, |f| f.w * f.h);
        let there = |node: &Node| node.frame().is_some_and(|frame| frame.has(at));
        let inside = here.children("").into_iter().filter(there).min_by(|a, b| size(a).total_cmp(&size(b)));
        let Some(inside) = inside else { break };
        here = inside;
    }
    Some(here)
}

/// Have a browser tell what its pages hold. On Windows it begins once a program asks for them as those for blind people
/// do, and stops by itself.
pub fn switch_tree(pid: u32, _kind: Kind, on: bool) -> bool {
    if on {
        let ask = move || {
            this_thread(Rank::Answers);
            if let Some(window) = main_window(pid) {
                wake(handle(window.number));
            }
        };
        let _ = std::thread::Builder::new().name("page".into()).spawn(ask);
    }
    on
}

/// The parts of a window in which Chromium draws, also inside an app that is made another way.
fn pages(window: HWND) -> Vec<HWND> {
    unsafe extern "system" fn keep(window: HWND, found: LPARAM) -> BOOL {
        if class(window).starts_with("Chrome_") {
            // SAFETY: this is the list below, which waits until all windows were gone through.
            unsafe { (*(found.0 as *mut Vec<HWND>)).push(window) };
        }
        true.into()
    }
    let mut found = Vec::new();
    unsafe {
        let _ = keep(window, LPARAM(&raw mut found as isize));
        let _ = EnumChildWindows(Some(window), Some(keep), LPARAM(&raw mut found as isize));
    }
    found.truncate(20);
    found
}

/// Ask for a page in all the ways that Chromium takes for a sign that somebody needs it.
fn wake(window: HWND) {
    // The number of a thing that is not there. Chromium offers it, and only a screen reader asks for it.
    const ANYBODY: isize = 1;
    for part in pages(window) {
        let _ = send(part, WM_GETOBJECT, 0, ANYBODY);
        let mut at = std::ptr::null_mut();
        let asked =
            unsafe { AccessibleObjectFromWindow(part, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut at) }.is_ok();
        if asked && !at.is_null() {
            // SAFETY: it succeeded, so this is the object, and it is ours.
            let old = unsafe { IAccessible::from_raw(at) };
            let _ = unsafe { (old.accChildCount(), old.get_accName(&VARIANT::from(0))) };
        }
        if let Some(Node::Control(page)) = document(part)
            && let Ok(text) = page.pattern::<IUIAutomationTextPattern>(UIA_TextPatternId)
        {
            let _ = unsafe { text.DocumentRange().and_then(|all| all.GetText(1)) };
        }
    }
}

/// The first page in a window, or in a part of one.
fn document(window: HWND) -> Option<Node> {
    let uia = uia().ok()?;
    Node::of(unsafe {
        let is_page = uia.uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(uia::DOCUMENT)).ok()?;
        let window = uia.uia.ElementFromHandle(window).ok()?;
        window.FindFirstBuildCache(TreeScope_Subtree, &is_page, &uia.one)
    })
}

pub fn has_page(target: &Target) -> bool {
    let window = handle(target.window);
    let mut parts = pages(window);
    // Firefox draws in the window itself.
    parts.push(window);
    let tells = |part| document(part).is_some_and(|page| !page.children("").is_empty());
    target.window != 0 && parts.into_iter().any(tells)
}

/// What has the keyboard of an app. In the background that is the field that was meant last.
pub fn focused(pid: u32) -> Option<Node> {
    if front_pid() != Some(pid) {
        let node = meant(pid)?;
        // As long as somebody goes on there, it stays the one that is meant.
        lock(&MEANT).all.iter_mut().filter(|m| m.pid == pid).for_each(|m| m.since = Instant::now());
        return Some(node);
    }
    let uia = uia().ok()?;
    Node::of(unsafe { uia.uia.GetFocusedElementBuildCache(&uia.one) })
}

/// Whether a password field has the keyboard. If nobody can tell, it may be one.
pub fn is_secret_focused() -> bool {
    let mut about = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..GUITHREADINFO::default() };
    let focused = unsafe { GetGUIThreadInfo(0, &mut about) }.map(|()| about.hwndFocus);
    if focused.is_ok_and(|w| class(w).to_lowercase().contains("edit") && style(w) & ES_PASSWORD != 0) {
        return true;
    }
    let ask = || -> Asked<bool> { Ok(unsafe { uia()?.uia.GetFocusedElement()?.CurrentIsPassword() }?.as_bool()) };
    let known = ask().or_else(|_| {
        // The field may have gone away in the very moment.
        sleep(Duration::from_millis(20));
        ask()
    });
    // A program that is out of reach tells nothing, and gets no key either.
    known.unwrap_or_else(|_| !front_pid().is_some_and(apps::is_out_of_reach))
}

/// A menu that this app has open, or the list of a box, for one that hangs on nothing in its window.
pub fn open_menu(pid: u32) -> Option<Node> {
    let is_menu = |node: &Node| matches!(node, Node::Control(c) if c.lately().is_ok_and(|said| said.is_menu()));
    if let Some(list) = apps::popups(pid).into_iter().find(|window| class(*window).eq_ignore_ascii_case(BOX_LIST)) {
        return Node::window(list);
    }
    apps::popups(pid).into_iter().take(6).find_map(|window| {
        // Browsers put some groups around theirs.
        let mut open = VecDeque::from([Node::window(window)?]);
        for _ in 0..30 {
            let node = open.pop_front()?;
            if is_menu(&node) {
                return Some(node);
            }
            open.extend(node.children(""));
        }
        None
    })
}

/// The menus of the window that an app works in, if they are those of Windows itself.
pub fn menu_bar(pid: u32) -> Option<Node> {
    let window = main_window(pid)?.number;
    let menu = unsafe { GetMenu(handle(window)) };
    (!menu.is_invalid()).then(|| Node::Menu { window, menu: menu.0 as isize, item: None })
}

pub fn kind(app: &App) -> Kind {
    let id = app.bundle_id.as_deref().unwrap_or_default().to_lowercase();
    if CANVAS.contains(&id.as_str()) {
        return Kind::Canvas;
    }
    match executable(app.pid).map_or(Kind::Native, |program| engine::of(&program)) {
        // Some apps have a page in a window that is their own.
        Kind::Native if main_window(app.pid).is_some_and(|window| !pages(handle(window.number)).is_empty()) => {
            Kind::Chromium { takes_clicks: false, electron: true }
        }
        kind => kind,
    }
}

const ONLY_IN_FRONT: &str = "Windows sends this only to the app in front";

pub fn click(_: &Target, _: Point, _: Button, _nth: u32, _: &[Modifier]) -> Result<(), String> {
    Err(ONLY_IN_FRONT.into())
}

pub fn wheel(_: &Target, _: Point, _dx: i32, _dy: i32) -> Result<(), String> {
    Err(ONLY_IN_FRONT.into())
}

pub fn has_key(_: char) -> bool {
    false
}

pub fn character(_pid: u32, _: char) -> Result<(), String> {
    Err(ONLY_IN_FRONT.into())
}

pub fn key(_pid: u32, _name: &str, _: &[Modifier]) -> Result<(), String> {
    Err(ONLY_IN_FRONT.into())
}

/// Put text where the owner's next paste takes it from.
pub fn copy(text: &str) {
    let text = apps::wide(text);
    // Another program may be reading it at this moment.
    let opened = (0..10).any(|i| {
        sleep(Duration::from_millis(if i == 0 { 0 } else { 10 }));
        unsafe { OpenClipboard(None) }.is_ok()
    });
    if !opened {
        return;
    }
    let put = || -> Asked<()> {
        unsafe {
            EmptyClipboard()?;
            let place = GlobalAlloc(GMEM_MOVEABLE, size_of_val(text.as_slice()))?;
            let into = GlobalLock(place).cast::<u16>();
            if !into.is_null() {
                // SAFETY: the place is as large as the text.
                std::ptr::copy_nonoverlapping(text.as_ptr(), into, text.len());
                let _ = GlobalUnlock(place);
                // Windows owns it from here on.
                SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(place.0)))?;
            }
        }
        Ok(())
    };
    if let Err(e) = put() {
        crate::trace(|| format!("nothing was copied ({e})"));
    }
    let _ = unsafe { CloseClipboard() };
}

/// Open a folder or a document. Without `front`, the owner's app is brought back by whoever asked, if it lost its place.
pub fn open(path: &Path, app: Option<&str>, front: bool, go_on: &dyn Fn() -> bool) -> Result<(App, How), String> {
    let path = apps::openable(path)?;
    if !go_on() {
        return Err("nobody waits for it any more".into());
    }
    let app = apps::open(&path, app, front)?;
    if front && go_on() {
        apps::raise(&app, None, go_on)?;
    }
    Ok((app, How::Done))
}

/// Open a page of the web in a new tab of this app, or of the default browser.
pub fn open_url(url: &str, app: Option<&str>, front: bool, go_on: &dyn Fn() -> bool) -> Result<(App, How), String> {
    if !go_on() {
        return Err("nobody waits for it any more".into());
    }
    let app = apps::open_url(url, app, front)?;
    if front && go_on() {
        apps::raise(&app, None, go_on)?;
    }
    Ok((app, How::Done))
}
