//! A scroll area inside a scrolling page.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::*;

/// Longer than this between two scroll events, and the second starts another stream: a
/// trackpad's momentum follows its lifted finger within a frame or two.
const STREAM_GAP: Duration = Duration::from_millis(150);

/// What a scroll area inside a page keeps between frames: its scroll, and who has the swipe
/// going on (`nested_scroll`).
#[derive(Clone, Default)]
pub struct NestedScroll {
    handle: ScrollHandle,
    swipe: Rc<Cell<Swipe>>,
}

impl NestedScroll {
    pub fn new() -> NestedScroll {
        NestedScroll::default()
    }
}

/// The swipe or wheel the area last saw, and when.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Swipe {
    owner: Owner,
    last: Option<Instant>,
}

/// Who a swipe belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Owner {
    /// Nothing seen yet.
    #[default]
    None,
    /// A swipe began over the area; its first move decides whose it is.
    Undecided,
    /// The area scrolls for the whole swipe, its momentum included, even past its end.
    Area,
    /// The page scrolls for the whole swipe: it began elsewhere, or with the area at its end
    /// that way.
    Page,
    /// A mouse wheel, which has no swipe: each notch goes to the area until it is at its end.
    Wheel,
}

/// What one scroll event over the area does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    /// The area keeps it: the page under it does not move.
    Keep,
    /// The page has it: the area's own move by it is taken back.
    GiveBack,
    /// The page has it and the area did not move.
    PassOn,
}

/// One event's facts, as the area sees it after GPUI has moved it by `delta`.
#[derive(Clone, Copy, Debug)]
struct Event {
    phase: TouchPhase,
    /// A trackpad's, which comes in swipes, not a wheel's notches.
    precise: bool,
    /// Within `STREAM_GAP` of the last event the area saw.
    continuing: bool,
    offset: Pixels,
    max: Pixels,
    delta: Pixels,
}

/// `area` scrolls up and down by itself, inside a page that scrolls too. GPUI hands a scroll to
/// every scroll area under the pointer, so the page would move with it, and it decides event by
/// event. Here, as on macOS, a swipe is decided once, as it begins: one that starts over the area
/// scrolls the area to its end and stops there, its momentum included; one that starts with the
/// area at its end that way, or elsewhere on the page, scrolls the page, the area left alone as
/// it passes under the pointer. A mouse wheel's notches go to the area until it is at its end.
pub fn nested_scroll(area: Stateful<Div>, scroll: &NestedScroll) -> Stateful<Div> {
    let NestedScroll { handle, swipe } = scroll.clone();
    area.overflow_y_scroll()
        .track_scroll(&scroll.handle)
        .on_scroll(move |event: &ScrollEvent, window, cx| {
            let now = cx.background_executor().now();
            let seen = swipe.get();
            let offset = handle.offset();
            let delta = event.delta.pixel_delta(window.line_height()).y;
            let (owner, action) = decide(
                seen.owner,
                Event {
                    phase: event.touch_phase,
                    precise: event.delta.precise(),
                    continuing: seen.last.is_some_and(|last| now - last < STREAM_GAP),
                    offset: offset.y,
                    max: handle.max_offset().y,
                    delta,
                },
            );
            swipe.set(Swipe {
                owner,
                last: Some(now),
            });
            match action {
                Action::Keep => cx.stop_propagation(),
                Action::GiveBack => handle.set_offset(point(offset.x, offset.y - delta)),
                Action::PassOn => {}
            }
        })
}

/// Whose the swipe is after `event`, and what the event does.
fn decide(owner: Owner, event: Event) -> (Owner, Action) {
    let owner = if event.phase == TouchPhase::Started {
        Owner::Undecided
    } else if !event.continuing {
        // A stream the area did not see begin: a trackpad's began elsewhere on the page.
        if event.precise {
            Owner::Page
        } else {
            Owner::Wheel
        }
    } else if !event.precise && owner != Owner::Wheel {
        Owner::Wheel
    } else {
        owner
    };
    let can_move = keeps_wheel(event.offset, event.max, event.delta);
    let owner = match owner {
        Owner::Undecided if event.delta != px(0.) => {
            if can_move {
                Owner::Area
            } else {
                Owner::Page
            }
        }
        owner => owner,
    };
    let action = match owner {
        Owner::Area => Action::Keep,
        Owner::Page if event.delta != px(0.) => Action::GiveBack,
        Owner::Wheel if can_move => Action::Keep,
        _ => Action::PassOn,
    };
    (owner, action)
}

/// Whether an area can take a scroll's `delta` (up is positive): it has moved by it already to
/// `offset` (0 at the top, `-max` at the end), and it could unless it was at its end that way.
fn keeps_wheel(offset: Pixels, max: Pixels, delta: Pixels) -> bool {
    let before = offset - delta;
    if delta < px(0.) {
        before + max > px(0.)
    } else if delta > px(0.) {
        before < px(0.)
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Event, Owner, decide, keeps_wheel};
    use gpui_kit::{TouchPhase, px};

}
