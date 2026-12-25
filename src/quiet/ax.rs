//! macOS Accessibility: what an app says about its windows and controls, and what it lets others do with them.

use super::{Facts, Fault, Rect};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFEqual, CFHash, CFNumber, CFRange, CFRetained, CFString, CFType, CGPoint, CGSize,
};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Once;
use std::time::{Duration, Instant};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXUIElementCreateSystemWide() -> NonNull<CFType>;
    fn AXUIElementCreateApplication(pid: i32) -> NonNull<CFType>;
    fn AXUIElementCopyAttributeValue(of: &CFType, name: &CFString, value: *mut Option<NonNull<CFType>>) -> i32;
    fn AXUIElementCopyMultipleAttributeValues(
        of: &CFType,
        names: &CFArray<CFString>,
        options: u32,
        values: *mut Option<NonNull<CFArray>>,
    ) -> i32;
    fn AXUIElementCopyActionNames(of: &CFType, names: *mut Option<NonNull<CFArray>>) -> i32;
    fn AXUIElementIsAttributeSettable(of: &CFType, name: &CFString, settable: *mut u8) -> i32;
    fn AXUIElementSetAttributeValue(of: &CFType, name: &CFString, value: &CFType) -> i32;
    fn AXUIElementPerformAction(of: &CFType, name: &CFString) -> i32;
    fn AXUIElementCopyElementAtPosition(app: &CFType, x: f32, y: f32, found: *mut Option<NonNull<CFType>>) -> i32;
    fn AXUIElementGetPid(of: &CFType, pid: *mut i32) -> i32;
    fn AXUIElementSetMessagingTimeout(of: &CFType, seconds: f32) -> i32;
    fn AXValueCreate(kind: u32, value: *const c_void) -> Option<NonNull<CFType>>;
    fn AXValueGetValue(value: &CFType, kind: u32, into: *mut c_void) -> u8;
}

pub const PERMISSION: &str = "eyeline has no Accessibility permission; allow it under Privacy & Security > System & \
     App Protection Override (Accessibility on macOS 15 and older), then start it again";

/// What to do when macOS 27.3 or later has eyeline limited to some apps, and this is not one of them.
const NOT_CHOSEN: &str = "macOS lets eyeline control only the apps that its owner chose; they can add this one, or \
     allow all, under Privacy & Security > System & App Protection Override";

/// `kAXErrorFailure` and `kAXErrorCannotComplete`: after an action, it may have happened all the same.
const FAILED: i32 = -25200;
const NO_ANSWER: i32 = -25204;
/// `kAXErrorInvalidUIElement`: the element is gone.
const GONE: i32 = -25202;
/// `kAXErrorAPIDisabled`: the whole of Accessibility is off for eyeline, or only this app is.
const NOT_ALLOWED: i32 = -25211;
/// `kAXErrorNoValue`: the element has nothing to say for this attribute.
pub const NO_VALUE: i32 = -25212;
/// The kinds of `AXValue`.
const POINT: u32 = 1;
const SIZE: u32 = 2;
const RANGE: u32 = 4;

/// How long one question to an app may take. A hung app must not hang eyeline.
const PATIENCE: f32 = 1.0;
/// How long an action may take. One that opens a menu or a question ends only when that is closed again.
const ACTION: f32 = 0.4;

/// The whole system, an app, or anything in it.
#[derive(Clone)]
pub struct Element(CFRetained<CFType>);

/// Accessibility elements are plain references that name something in another process.
unsafe impl Send for Element {}

impl PartialEq for Element {
    fn eq(&self, other: &Element) -> bool {
        CFEqual(Some(&self.0), Some(&other.0))
    }
}

/// One of the answers to `Element::many`. An attribute that an element does not have is none of these types.
pub struct Answer(CFRetained<CFType>);

impl Answer {
    pub fn text(&self) -> Option<String> {
        words(&self.0)
    }

    pub fn number(&self) -> Option<f64> {
        self.0.downcast_ref::<CFNumber>()?.as_f64()
    }
}

/// What can be written to an attribute.
pub enum Value<'a> {
    Yes(bool),
    Text(&'a str),
    Number(f64),
    /// Start and length, in UTF-16 units.
    Range(usize, usize),
}

/// What every element is asked for at once. The order is that of `FACTS`.
const FACTS: [&str; 12] = [
    "AXRole",
    "AXSubrole",
    "AXTitle",
    "AXDescription",
    "AXValue",
    "AXEnabled",
    "AXFocused",
    "AXPosition",
    "AXSize",
    "AXPlaceholderValue",
    "AXSelected",
    "AXHelp",
];

pub fn trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

impl Element {
    pub fn system() -> Element {
        static ONCE: Once = Once::new();
        let system = Element(unsafe { CFRetained::from_raw(AXUIElementCreateSystemWide()) });
        // Set on the system-wide element, this holds for every request.
        ONCE.call_once(|| unsafe {
            AXUIElementSetMessagingTimeout(&system.0, PATIENCE);
        });
        system
    }

    pub fn app(pid: u32) -> Element {
        Element::system();
        Element(unsafe { CFRetained::from_raw(AXUIElementCreateApplication(pid as i32)) })
    }

    pub fn pid(&self) -> Result<u32, i32> {
        let mut pid = 0;
        match unsafe { AXUIElementGetPid(&self.0, &mut pid) } {
            0 => Ok(pid as u32),
            code => Err(code),
        }
    }

    /// The same for equal elements.
    pub fn hash(&self) -> usize {
        CFHash(Some(&self.0))
    }

    fn get(&self, name: &str) -> Result<CFRetained<CFType>, i32> {
        let mut value = None;
        let code =
            timed(name, || unsafe { AXUIElementCopyAttributeValue(&self.0, &CFString::from_str(name), &mut value) });
        // SAFETY: "Copy" hands over one reference.
        value.filter(|_| code == 0).map(|v| unsafe { CFRetained::from_raw(v) }).ok_or(code)
    }

    pub fn is(&self, name: &str) -> bool {
        self.says(name) == Some(true)
    }

    /// Yes, no, or nothing at all.
    pub fn says(&self, name: &str) -> Option<bool> {
        yes(&*self.get(name).ok()?)
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        self.get(name).ok()?.downcast_ref::<CFNumber>()?.as_f64()
    }

    pub fn text(&self, name: &str) -> Option<String> {
        words(&*self.get(name).ok()?)
    }

    /// Another element that this one names, such as its window.
    pub fn element(&self, name: &str) -> Result<Element, i32> {
        self.get(name).map(Element)
    }

    pub fn elements(&self, name: &str) -> Vec<Element> {
        self.get(name).ok().and_then(list).unwrap_or_default().into_iter().map(Element).collect()
    }

    /// Start and length, in UTF-16 units.
    pub fn range(&self, name: &str) -> Option<(usize, usize)> {
        let value = self.get(name).ok()?;
        let mut range = CFRange { location: 0, length: 0 };
        // SAFETY: the kind makes the call write a CFRange, or nothing.
        let read = unsafe { AXValueGetValue(&value, RANGE, (&raw mut range).cast()) } != 0;
        (read && range.location >= 0 && range.length >= 0).then_some((range.location as usize, range.length as usize))
    }

    /// Where it is on the screen.
    pub fn frame(&self) -> Option<Rect> {
        frame(&*self.get("AXPosition").ok()?, &*self.get("AXSize").ok()?)
    }

    pub fn parent(&self) -> Option<Element> {
        self.element("AXParent").ok()
    }

    pub fn window(&self) -> Option<Element> {
        self.element("AXWindow").ok()
    }

    /// The rows in view of a list, which may have thousands, with the menu that a right click opened. Of anything
    /// else, everything inside.
    pub fn children(&self, role: &str) -> Vec<Element> {
        let rows = matches!(role, "AXTable" | "AXOutline" | "AXList" | "AXBrowser");
        let mut seen = if rows { self.elements("AXVisibleRows") } else { Vec::new() };
        if seen.is_empty() {
            return self.elements("AXChildren");
        }
        seen.extend(self.element("AXShownMenuUIElement"));
        seen
    }

    /// Several attributes with one question, in the order asked for.
    pub fn many(&self, names: &[&'static str]) -> Result<Vec<Answer>, Fault> {
        let list_of: Vec<_> = names.iter().map(|name| CFString::from_static_str(name)).collect();
        let mut values = None;
        let list_of = CFArray::from_retained_objects(&list_of);
        let ask = || unsafe { AXUIElementCopyMultipleAttributeValues(&self.0, &list_of, 0, &mut values) };
        let code = timed(names[0], ask);
        // SAFETY: "Copy" hands over one reference.
        let values = values.filter(|_| code == 0).map(|v| unsafe { CFRetained::<CFArray>::from_raw(v) });
        let values = values.and_then(|v| list(v.into())).filter(|v| v.len() == names.len());
        Ok(values.ok_or_else(|| fault(code))?.into_iter().map(Answer).collect())
    }

    /// Everything that `Facts` holds, in one question.
    pub fn facts(&self) -> Result<Facts, Fault> {
        let answers = self.many(&FACTS)?;
        let text = |i: usize| answers[i].text().unwrap_or_default();
        let role = text(0);
        if role.is_empty() {
            return Err(Fault::Gone);
        }
        let number = answers[4].number();
        let on = yes(&answers[4].0).map(|on| f64::from(u8::from(on)));
        Ok(Facts {
            role,
            subrole: text(1),
            label: [2, 3, 9, 11].map(text).into_iter().find(|t| !t.trim().is_empty()).unwrap_or_default(),
            value: answers[4].text().or_else(|| number.or(on).map(|n| n.to_string())),
            enabled: yes(&answers[5].0) != Some(false),
            focused: yes(&answers[6].0) == Some(true),
            selected: yes(&answers[10].0) == Some(true),
            frame: frame(&answers[7].0, &answers[8].0).unwrap_or_default(),
        })
    }

    pub fn can(&self, action: &str) -> bool {
        self.actions().iter().any(|known| known == action)
    }

    pub fn actions(&self) -> Vec<String> {
        let mut names = None;
        let code = timed("actions", || unsafe { AXUIElementCopyActionNames(&self.0, &mut names) });
        // SAFETY: "Copy" hands over one reference.
        let names = names.filter(|_| code == 0).map(|v| unsafe { CFRetained::<CFArray>::from_raw(v) });
        names.and_then(|v| list(v.into())).unwrap_or_default().iter().filter_map(|name| words(name)).collect()
    }

    pub fn settable(&self, name: &str) -> bool {
        let mut settable = 0;
        let code = unsafe { AXUIElementIsAttributeSettable(&self.0, &CFString::from_str(name), &mut settable) };
        code == 0 && settable != 0
    }

    pub fn set(&self, name: &str, value: Value) -> Result<(), Fault> {
        self.try_set(name, &value).map_err(fault)
    }

    pub fn try_set(&self, name: &str, value: &Value) -> Result<(), i32> {
        let name = CFString::from_str(name);
        let code = unsafe {
            match value {
                Value::Yes(on) => AXUIElementSetAttributeValue(&self.0, &name, CFBoolean::new(*on)),
                Value::Text(text) => AXUIElementSetAttributeValue(&self.0, &name, &CFString::from_str(text)),
                Value::Number(n) => AXUIElementSetAttributeValue(&self.0, &name, &CFNumber::new_f64(*n)),
                Value::Range(at, length) => {
                    let range = CFRange { location: *at as isize, length: *length as isize };
                    let range = AXValueCreate(RANGE, (&raw const range).cast());
                    let Some(range) = range.map(|r| CFRetained::<CFType>::from_raw(r)) else { return Err(FAILED) };
                    AXUIElementSetAttributeValue(&self.0, &name, &range)
                }
            }
        };
        if code == 0 { Ok(()) } else { Err(code) }
    }

    pub fn perform(&self, action: &str) -> Result<(), Fault> {
        let code = unsafe {
            AXUIElementSetMessagingTimeout(&self.0, ACTION);
            let code = timed(action, || AXUIElementPerformAction(&self.0, &CFString::from_str(action)));
            // Back to what holds for every request.
            AXUIElementSetMessagingTimeout(&self.0, 0.0);
            code
        };
        if code == 0 { Ok(()) } else { Err(fault(code)) }
    }

    /// What this app has at a point of the screen, also when other apps cover it.
    pub fn at(&self, (x, y): (f64, f64)) -> Option<Element> {
        let mut found = None;
        let code = unsafe { AXUIElementCopyElementAtPosition(&self.0, x as f32, y as f32, &mut found) };
        // SAFETY: "Copy" hands over one reference.
        found.filter(|_| code == 0).map(|e| Element(unsafe { CFRetained::from_raw(e) }))
    }
}

/// Tell the live check which question an app took long to answer.
fn timed(what: &str, ask: impl FnOnce() -> i32) -> i32 {
    let began = Instant::now();
    let code = ask();
    if began.elapsed() > Duration::from_millis(90) {
        crate::trace(|| format!("{what} took {:?} and answered {code}", began.elapsed()));
    }
    code
}

fn yes(value: &CFType) -> Option<bool> {
    value.downcast_ref::<CFBoolean>().map(CFBoolean::as_bool)
}

fn words(value: &CFType) -> Option<String> {
    value.downcast_ref::<CFString>().map(CFString::to_string)
}

fn list(value: CFRetained<CFType>) -> Option<Vec<CFRetained<CFType>>> {
    let list = value.downcast::<CFArray>().ok()?;
    // SAFETY: whatever Accessibility puts in an array is a CFType.
    Some(unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(list) }.to_vec())
}

fn frame(origin: &CFType, size: &CFType) -> Option<Rect> {
    let (mut o, mut s) = (CGPoint::default(), CGSize::default());
    // SAFETY: the kind makes the call write a CGPoint and a CGSize, or nothing.
    let read = unsafe {
        AXValueGetValue(origin, POINT, (&raw mut o).cast()) != 0
            && AXValueGetValue(size, SIZE, (&raw mut s).cast()) != 0
    };
    read.then_some(Rect { x: o.x, y: o.y, w: s.width, h: s.height })
}

fn fault(code: i32) -> Fault {
    match code {
        GONE => Fault::Gone,
        NO_ANSWER | FAILED => Fault::Perhaps,
        code => Fault::No(explain(code)),
    }
}

pub fn explain(code: i32) -> String {
    reason(trusted(), code)
}

fn reason(trusted: bool, code: i32) -> String {
    match code {
        _ if !trusted => PERMISSION.into(),
        NOT_ALLOWED => NOT_CHOSEN.into(),
        _ => format!("Accessibility error {code}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_says_what_the_owner_can_do_about_it() {
        assert!(reason(false, NOT_ALLOWED).contains("no Accessibility permission"));
        assert!(reason(true, NOT_ALLOWED).contains("only the apps that its owner chose"));
        assert_eq!(reason(true, -25204), "Accessibility error -25204");
    }

    #[test]
    fn an_app_that_did_not_answer_may_have_done_it_all_the_same() {
        assert!(matches!(fault(NO_ANSWER), Fault::Perhaps));
        assert!(matches!(fault(GONE), Fault::Gone));
        assert!(matches!(fault(-25206), Fault::No(_)));
    }
}
