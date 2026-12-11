use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::*;

const STREAM_GAP: Duration = Duration::from_millis(150);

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

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Swipe {
    owner: Owner,
    last: Option<Instant>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Owner {
    #[default]
    None,
    Undecided,
    Area,
    Page,
    Wheel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Keep,
    GiveBack,
    PassOn,
}

#[derive(Clone, Copy, Debug)]
struct Event {
    phase: TouchPhase,
    precise: bool,
    continuing: bool,
    offset: Pixels,
    max: Pixels,
    delta: Pixels,
}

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

fn decide(owner: Owner, event: Event) -> (Owner, Action) {
    let owner = if event.phase == TouchPhase::Started {
        Owner::Undecided
    } else if !event.continuing {
        owner_of_unseen_stream(event.precise)
    } else if !event.precise && owner != Owner::Wheel {
        Owner::Wheel
    } else {
        owner
    };
    let can_move = can_scroll_by(event.offset, event.max, event.delta);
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

fn owner_of_unseen_stream(precise: bool) -> Owner {
    if precise { Owner::Page } else { Owner::Wheel }
}

fn can_scroll_by(offset: Pixels, max: Pixels, delta: Pixels) -> bool {
    let offset_before = offset - delta;
    if delta < px(0.) {
        offset_before + max > px(0.)
    } else if delta > px(0.) {
        offset_before < px(0.)
    } else {
        false
    }
}
