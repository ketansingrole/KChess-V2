//! Room on the disk before a download: the profile's free space is read when the download is
//! asked for, and one that would leave the disk almost full asks first. The game databases, the
//! puzzles, the speech model and Stockfish all go through it.

use gpui_kit::*;
use kchess_contracts::calls;
use kchess_ui_app::log::ResultExt as _;

use crate::core::AppCore;
use crate::widgets;

/// What a download must leave free, so the computer and its other programs keep working.
const KEEP_FREE: u64 = 2 * 1024 * 1024 * 1024;

/// The bytes free on the profile's disk when they are too few for something that takes `takes`
/// bytes (unknown: none) and `KEEP_FREE` besides; `None` when there is room or the system did
/// not say.
#[doc(hidden)]
pub fn short_of_room(free: Option<u64>, takes: Option<u64>) -> Option<u64> {
    let free = free?;
    let need = takes.unwrap_or(0).saturating_add(KEEP_FREE);
    (free < need).then_some(free)
}

/// What the warning says: the room left, and what this takes when that is known.
fn room_left(free: u64, takes: Option<u64>) -> String {
    let free = widgets::format_bytes(free as f64);
    match takes {
        Some(takes) => format!(
            "{free} is free. This could take about {}.",
            widgets::format_bytes(takes as f64)
        ),
        None => format!("{free} is free."),
    }
}

/// The free space a test pins, whatever the disk running it says.
#[cfg(any(test, feature = "test-support"))]
pub struct PinnedFreeSpace(pub u64);

#[cfg(any(test, feature = "test-support"))]
impl Global for PinnedFreeSpace {}

/// Run `start` when the disk has room for `takes` bytes more (`short_of_room`), its free space
/// read now; otherwise only once the person says to `go` ahead anyway ("Download anyway").
pub fn with_room(
    takes: Option<u64>,
    go: &'static str,
    window: &mut Window,
    cx: &mut App,
    start: impl Fn(&mut Window, &mut App) + 'static,
) {
    let asked = cx.global::<AppCore>().request(calls::FreeSpace {});
    window
        .spawn(cx, async move |cx| {
            // A disk that cannot be read is not called full: the download goes ahead.
            let free = asked.await.warn_on_err().flatten();
            cx.update(|window, cx| {
                #[cfg(any(test, feature = "test-support"))]
                let free = cx
                    .try_global::<PinnedFreeSpace>()
                    .map_or(free, |pinned| Some(pinned.0));
                match short_of_room(free, takes) {
                    None => start(window, cx),
                    Some(free) => widgets::confirm_danger(
                        window,
                        cx,
                        "Your disk is almost full",
                        room_left(free, takes),
                        go,
                        start,
                    ),
                }
            })
            .ok();
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::{KEEP_FREE, room_left, short_of_room};

}
