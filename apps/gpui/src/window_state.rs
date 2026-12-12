use std::path::Path;
use std::time::Duration;

use crate::prefs::ViewPreference;
use gpui_kit::*;

pub(crate) const DEFAULT_SIZE: (f32, f32) = (1320., 880.);
pub(crate) const MIN_SIZE: (f32, f32) = kchess_ui_nav::interface_zoom::SMALLEST_WINDOW_AT_100;
const TITLE_STRIP_HEIGHT: f32 = 52.;
const TITLE_STRIP_MIN_WIDTH: f32 = 120.;
const SAVE_DELAY: Duration = Duration::from_millis(500);
const LEGACY_FILE: &str = "window-state.json";

pub(crate) use kchess_contracts::types::WindowState;

pub(crate) type Area = (f32, f32, f32, f32);

pub(crate) fn parse(text: &str) -> Option<WindowState> {
    usable(serde_json::from_str(text).ok()?)
}

pub(crate) fn usable(state: WindowState) -> Option<WindowState> {
    let finite = [state.x, state.y, state.width, state.height]
        .iter()
        .all(|n| n.is_finite());
    (finite && state.width > 0. && state.height > 0.).then_some(WindowState {
        x: state.x.round(),
        y: state.y.round(),
        width: state.width.round(),
        height: state.height.round(),
        ..state
    })
}

fn title_strip_display(state: &WindowState, areas: &[Area]) -> Option<Area> {
    areas.iter().copied().find(|&(x, y, width, height)| {
        let overlap = (state.x + state.width).min(x + width) - state.x.max(x);
        overlap >= TITLE_STRIP_MIN_WIDTH.min(state.width)
            && state.y >= y
            && state.y + TITLE_STRIP_HEIGHT <= y + height
    })
}

pub(crate) fn restored(
    saved: Option<&WindowState>,
    areas: &[Area],
    primary: Area,
) -> (Option<(f32, f32)>, (f32, f32)) {
    let fit = |(width, height): (f32, f32), area: Area| {
        (
            width.min(area.2).max(MIN_SIZE.0),
            height.min(area.3).max(MIN_SIZE.1),
        )
    };
    let Some((saved, area)) =
        saved.and_then(|saved| Some((saved, title_strip_display(saved, areas)?)))
    else {
        return (None, fit(DEFAULT_SIZE, primary));
    };
    let (width, height) = fit((saved.width, saved.height), area);
    let x = saved.x.min(area.0 + area.2 - width).max(area.0);
    let y = saved.y.min(area.1 + area.3 - height).max(area.1);
    (Some((x, y)), (width, height))
}

pub(crate) fn read(cx: &App) -> Option<WindowState> {
    crate::prefs::get(cx).window_state.and_then(usable)
}

pub(crate) fn init(profile: &Path, cx: &mut App) {
    crate::prefs::take_file(cx, &profile.join(LEGACY_FILE), |text| {
        Some(ViewPreference::WindowState(Some(parse(text)?)))
    });
}

pub(crate) fn bounds(cx: &App) -> (Option<WindowBounds>, WindowState) {
    bounds_for(read(cx), cx)
}

pub(crate) fn bounds_for(
    saved: Option<WindowState>,
    cx: &App,
) -> (Option<WindowBounds>, WindowState) {
    let area = |bounds: Bounds<Pixels>| {
        (
            bounds.origin.x.as_f32(),
            bounds.origin.y.as_f32(),
            bounds.size.width.as_f32(),
            bounds.size.height.as_f32(),
        )
    };
    let areas: Vec<Area> = cx
        .displays()
        .iter()
        .map(|display| area(display.visible_bounds()))
        .collect();
    let primary = cx
        .primary_display()
        .map(|display| area(display.visible_bounds()))
        .unwrap_or((0., 0., DEFAULT_SIZE.0, DEFAULT_SIZE.1));
    let (place, (width, height)) = restored(saved.as_ref(), &areas, primary);
    let windowed = match place {
        Some((x, y)) => Bounds::new(point(px(x), px(y)), size(px(width), px(height))),
        None => Bounds::centered(None, size(px(width), px(height)), cx),
    };
    let state = WindowState {
        x: windowed.origin.x.as_f32(),
        y: windowed.origin.y.as_f32(),
        width,
        height,
        maximized: saved.is_some_and(|s| s.maximized),
        full_screen: saved.is_some_and(|s| s.full_screen),
    };
    let bounds = if state.full_screen {
        WindowBounds::Fullscreen(windowed)
    } else if state.maximized {
        WindowBounds::Maximized(windowed)
    } else {
        WindowBounds::Windowed(windowed)
    };
    (Some(bounds), state)
}

pub(crate) fn track<V: 'static>(window: &mut Window, cx: &mut Context<V>) -> Subscription {
    let pending: std::rc::Rc<std::cell::RefCell<Option<Task<()>>>> = Default::default();
    cx.observe_window_bounds(window, move |_, window, cx| {
        let bounds = window.window_bounds();
        let (normal, maximized, full_screen) = match bounds {
            WindowBounds::Windowed(bounds) => (bounds, false, false),
            WindowBounds::Maximized(bounds) => (bounds, true, false),
            WindowBounds::Fullscreen(bounds) => (bounds, false, true),
        };
        let state = WindowState {
            x: normal.origin.x.as_f32(),
            y: normal.origin.y.as_f32(),
            width: normal.size.width.as_f32(),
            height: normal.size.height.as_f32(),
            maximized,
            full_screen,
        };
        *pending.borrow_mut() = Some(cx.spawn(async move |_, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            cx.update(|cx| {
                crate::prefs::set(cx, ViewPreference::WindowState(Some(state)));
                crate::launch::remember(Some(state), cx);
            });
        }));
    })
}
