//! Which part of a window somebody means who says only "scroll down".

use super::{ACROSS, DOWN, Kind, Node, Point, Rect, Target, desk};
use crate::input::desktop;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How much of a window is looked at, and for how long. The best area by then has to do.
const PARTS: usize = 400;
const LOOKS: Duration = Duration::from_millis(120);
/// How far up from a control its area may be. Web pages go deep.
const CLIMB: usize = 40;
/// These hold many parts or none, but no area of their own.
const PASSED_BY: [&str; 9] = [
    "AXTable",
    "AXOutline",
    "AXList",
    "AXTextArea",
    "AXTextField",
    "AXStaticText",
    "AXImage",
    "AXToolbar",
    "AXMenuBar",
];

/// The area under the owner's pointer, else the one that has the keyboard, else the largest one, and where in it.
pub fn meant(target: &Target, across: bool) -> Option<(Point, Option<Node>)> {
    let pointer = desk::pointer().filter(|at| {
        let on_top = || desktop::at(at.0, at.1).is_ok_and(|there| there.app.pid == target.app.pid);
        target.frame.has(*at) && on_top()
    });
    if target.kind == Kind::Canvas {
        // It tells of no area.
        return pointer.map(|at| (at, None));
    }
    if let Some(at) = pointer
        && let Some((node, _)) = desk::hit(target, at).and_then(|node| around(node, across))
    {
        return Some((at, Some(node)));
    }
    let focused = desk::focused(target.app.pid).and_then(|node| around(node, across));
    let focused = focused.map(|(node, frame)| (node, frame.within(&target.frame)));
    let (node, seen) = focused.filter(|(_, seen)| !seen.is_empty()).or_else(|| largest(target, across))?;
    Some((seen.middle(), Some(node)))
}

/// The area or page that a control lies in.
fn around(node: Node, across: bool) -> Option<(Node, Rect)> {
    let mut here = node;
    for _ in 0..CLIMB {
        let facts = here.facts().ok()?;
        if facts.role == "AXWebArea" || scrolls(&here, &facts.role, facts.frame, across) {
            return Some((here, facts.frame));
        }
        here = here.parent()?;
    }
    None
}

/// Whether this is an area with more in it than it shows.
fn scrolls(node: &Node, role: &str, frame: Rect, across: bool) -> bool {
    let long = |r: Rect| if across { r.w } else { r.h };
    desk::may_scroll(role)
        && node.element(if across { ACROSS } else { DOWN }).is_ok_and(|bar| {
            match node.elements("AXContents").first().and_then(Node::frame) {
                Some(inside) => long(inside) > long(frame) + 1.0,
                None => bar.is("AXEnabled"),
            }
        })
}

/// The one that takes up most of the window. In a browser that is a page, however small beside its lists.
fn largest(target: &Target, across: bool) -> Option<(Node, Rect)> {
    let (web, began) = (target.kind.is_web(), Instant::now());
    let mut open = VecDeque::from([(desk::window_of(target)?, target.frame)]);
    let mut best = None::<((bool, f64), Node, Rect)>;
    for _ in 0..PARTS {
        let Some((node, room)) = open.pop_front().filter(|_| began.elapsed() < LOOKS) else { break };
        let Ok(facts) = node.facts() else { continue };
        // Some groups do not say how large they are.
        let seen = if facts.frame.is_empty() { room } else { facts.frame.within(&room) };
        let page = facts.role == "AXWebArea";
        let worth = (web && page, seen.w * seen.h);
        let smaller = best.as_ref().is_some_and(|(least, ..)| worth <= *least);
        let passed_by = PASSED_BY.contains(&facts.role.as_str()) && !desk::may_scroll(&facts.role);
        if seen.is_empty() || smaller && (page || !web) || passed_by {
            continue;
        }
        let area = page || scrolls(&node, &facts.role, facts.frame, across);
        // The lists of a browser can lie around its page.
        if !page && (web || !area) {
            open.extend(node.children(&facts.role).into_iter().map(|inside| (inside, seen)));
        }
        if area && !smaller {
            best = Some((worth, node, seen));
        }
    }
    best.map(|(_, node, seen)| (node, seen))
}
