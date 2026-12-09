//! Interface size: the whole
//! window scaled together, like a browser's page zoom, through the window zoom KChess adds to
//! GPUI (vendor/gpui-pre/KCHESS-PATCH.md). `auto` follows the display; the setting is the view
//! preference `kchess:interface-zoom`, kept by the core. ⌘+ and ⌘− step it, ⌘0 returns to
//! Auto.

use std::path::Path;

pub use actions::{ZoomIn, ZoomOut};

#[expect(
    clippy::disallowed_types,
    reason = "GPUI builds an action from its JSON in a keymap (Action::build)"
)]
mod actions {
    gpui_kit::actions!(
        kchess,
        [
            /// One interface size larger (⌘+), as the menu's View says and Settings names.
            ZoomIn,
            /// One interface size smaller (⌘−).
            ZoomOut
        ]
    );
}

#[cfg(target_os = "macos")]
use crate::shell::TOPBAR_HEIGHT;
use gpui_kit::*;
use kchess_ui_app::prefs::ViewPreference;

/// Where releases before the setting was a view preference kept it, as `{"zoom": …}`.
const LEGACY_FILE: &str = "interface-zoom.json";

/// That file: `zoom` a percent, or `"auto"` (or anything else, which reads as Auto).
#[derive(serde::Deserialize)]
struct LegacyFile {
    #[serde(default)]
    zoom: Option<LegacyZoom>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum LegacyZoom {
    Percent(u64),
    Other(serde::de::IgnoredAny),
}

pub const PERCENTS: [u16; 13] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300];

pub const SMALLEST_WINDOW_AT_100: (f32, f32) = (640., 620.);

/// The workspace a 100% interface is designed for, in the display's own points.
const DESIGN_LONG_SIDE: f32 = 2560.;
const DESIGN_SHORT_SIDE: f32 = 1360.;
/// Where the traffic lights sit: 12pt in, beside the sidebar toggle.
#[cfg(target_os = "macos")]
const TRAFFIC_LIGHT_X: f32 = 12.;

/// `auto`, or one of `PERCENTS`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Auto,
    Percent(u16),
}

impl Setting {
    /// The setting a kept percent stands for: Auto when none is kept or it is not a step.
    fn of(percent: Option<u16>) -> Setting {
        percent
            .filter(|n| PERCENTS.contains(n))
            .map_or(Setting::Auto, Setting::Percent)
    }

    /// The setting in an earlier release's file; `None` when the file is not one.
    fn parse(text: &str) -> Option<Setting> {
        let saved: LegacyFile = serde_json::from_str(text).ok()?;
        Some(Setting::of(match saved.zoom {
            Some(LegacyZoom::Percent(n)) => u16::try_from(n).ok(),
            Some(LegacyZoom::Other(_)) | None => None,
        }))
    }

    /// The preference that keeps it: Auto keeps none.
    fn kept(self) -> ViewPreference {
        ViewPreference::InterfaceZoom(match self {
            Setting::Auto => None,
            Setting::Percent(percent) => Some(percent),
        })
    }
}

/// What `auto` picks for a work area: 100% up to a 1440p-sized workspace, then the largest step
/// that keeps the interface's share of the screen; never below 100%.
pub(crate) fn auto_percent(width: f32, height: f32) -> u16 {
    let (long, short) = (width.max(height), width.min(height));
    let ratio = (long / DESIGN_LONG_SIDE).min(short / DESIGN_SHORT_SIDE) * 100.;
    // A few percent of slack: a taskbar along the long side must not cost a step.
    PERCENTS
        .into_iter()
        .rev()
        .find(|step| *step >= 100 && f32::from(*step) <= ratio + 3.)
        .unwrap_or(100)
}

pub fn largest_fitting(width: f32, height: f32) -> u16 {
    PERCENTS
        .into_iter()
        .rev()
        .find(|step| {
            let (smallest_width, smallest_height) = smallest_window(*step);
            smallest_width <= width && smallest_height <= height
        })
        .unwrap_or(PERCENTS[0])
}

pub fn smallest_window(percent: u16) -> (f32, f32) {
    let factor = f32::from(percent) / 100.;
    (
        (SMALLEST_WINDOW_AT_100.0 * factor).round(),
        (SMALLEST_WINDOW_AT_100.1 * factor).round(),
    )
}

/// The next step from `percent` in `direction`, held at the ends.
#[doc(hidden)]
pub fn step(percent: u16, direction: i8) -> u16 {
    if direction > 0 {
        PERCENTS
            .into_iter()
            .find(|step| *step > percent)
            .unwrap_or(300)
    } else {
        PERCENTS
            .into_iter()
            .rev()
            .find(|step| *step < percent)
            .unwrap_or(PERCENTS[0])
    }
}

/// The setting chosen, from anywhere.
pub fn setting(cx: &App) -> Setting {
    Setting::of(kchess_ui_app::prefs::get(cx).interface_zoom)
}

/// Move the setting out of the file an earlier release kept it in (`profile`'s
/// `interface-zoom.json`), once, after the view preferences are read and before the window opens.
pub fn init(profile: &Path, cx: &mut App) {
    kchess_ui_app::prefs::take_file(cx, &profile.join(LEGACY_FILE), |text| {
        Setting::parse(text).map(Setting::kept)
    });
}

/// What `auto` picks for the display the window is on.
pub fn auto_for(window: &Window, cx: &App) -> u16 {
    window.display(cx).map_or(100, |display| {
        let area = display.visible_bounds().size;
        auto_percent(area.width.as_f32(), area.height.as_f32())
    })
}

pub fn largest_for(window: &Window, cx: &App) -> u16 {
    window
        .display(cx)
        .map_or(PERCENTS[PERCENTS.len() - 1], |display| {
            let area = display.visible_bounds().size;
            largest_fitting(area.width.as_f32(), area.height.as_f32())
        })
}

/// The percent in effect in `window`.
pub fn percent(window: &Window, cx: &App) -> u16 {
    let chosen = match setting(cx) {
        Setting::Auto => auto_for(window, cx),
        Setting::Percent(percent) => percent,
    };
    chosen.min(largest_for(window, cx))
}

/// Zoom the window as the setting says; the traffic lights stay centred on the top bar.
pub fn apply(window: &mut Window, cx: &App) {
    let percent = percent(window, cx);
    let factor = f32::from(percent) / 100.;
    window.set_zoom(factor);
    hold_smallest_window(percent, window);
    #[cfg(target_os = "macos")]
    window.set_traffic_light_centre(traffic_lights(factor));
}

/// Where the traffic lights' middle goes in a window zoomed by `factor`: on the top bar's
/// middle (`TOPBAR_HEIGHT` at 100%). macOS centres them by their own height, which differs between its releases.
#[cfg(target_os = "macos")]
fn traffic_lights(factor: f32) -> Point<Pixels> {
    point(px(TRAFFIC_LIGHT_X), TOPBAR_HEIGHT * factor / 2.)
}

fn hold_smallest_window(percent: u16, window: &mut Window) {
    let (width, height) = smallest_window(percent);
    let smallest = size(px(width), px(height));
    window.set_min_size(Some(smallest));
    let viewport = window.viewport_size();
    let content = size(
        viewport.width * window.zoom(),
        viewport.height * window.zoom(),
    );
    if content.width < smallest.width || content.height < smallest.height {
        window.resize(size(
            content.width.max(smallest.width),
            content.height.max(smallest.height),
        ));
    }
}

/// Choose a setting, save it, and zoom `window` (the app's one window) to it.
pub fn choose(chosen: Setting, window: &mut Window, cx: &mut App) {
    kchess_ui_app::prefs::set(cx, chosen.kept());
    apply(window, cx);
}

/// One step larger or smaller than what `window` shows, or (0) back to Auto.
pub fn step_window(direction: i8, window: &mut Window, cx: &mut App) {
    let setting = if direction == 0 {
        Setting::Auto
    } else {
        Setting::Percent(step(percent(window, cx), direction).min(largest_for(window, cx)))
    };
    choose(setting, window, cx);
}

#[cfg(test)]
mod tests {
    use super::{Setting, auto_percent, step};

    #[test]
    fn auto_scales_up_only_for_workspaces_larger_than_1440p() {
        assert_eq!(auto_percent(1280., 760.), 100);
        assert_eq!(auto_percent(1920., 1040.), 100);
        assert_eq!(auto_percent(2560., 1400.), 100);
        // An ultrawide 1440p screen is wider, not denser.
        assert_eq!(auto_percent(3440., 1400.), 100);
        assert_eq!(auto_percent(3840., 2120.), 150);
        assert_eq!(auto_percent(2160., 3800.), 150);
        assert_eq!(auto_percent(5120., 2850.), 200);
        assert_eq!(auto_percent(7680., 4280.), 300);
        assert_eq!(auto_percent(2560., 1410.), 100);
    }

    /// They once sat 4pt right of where they belong, and on macOS 27 2pt below the top bar's
    /// middle: their top was placed for 10pt buttons. Their middle is the top bar's, 12pt in.
    #[cfg(target_os = "macos")]
    #[test]
    fn traffic_lights_centre_on_the_top_bar_12pt_in() {
        use gpui_kit::px;
        for factor in [0.5, 0.76, 1., 1.25, 2.] {
            let centre = super::traffic_lights(factor);
            assert_eq!(centre.x, px(12.), "beside the toggle at {factor}");
            let middle = super::TOPBAR_HEIGHT * factor / 2.;
            assert_eq!(centre.y, middle, "on the top bar's middle at {factor}");
        }
    }

    #[test]
    fn the_smallest_window_grows_with_the_interface() {
        assert_eq!(super::smallest_window(100), (640., 620.));
        assert_eq!(super::smallest_window(150), (960., 930.));
        assert_eq!(super::smallest_window(300), (1920., 1860.));
    }

    #[test]
    fn the_largest_step_keeps_the_smallest_window_on_the_display() {
        assert_eq!(super::largest_fitting(1920., 1080.), 150);
        assert_eq!(super::largest_fitting(1440., 875.), 125);
        assert_eq!(super::largest_fitting(2560., 1415.), 200);
        assert_eq!(super::largest_fitting(3840., 2135.), 300);
        assert_eq!(super::largest_fitting(1280., 720.), 110);
        assert_eq!(super::largest_fitting(300., 300.), 50);
    }

    #[test]
    fn auto_never_asks_for_more_than_fits() {
        for (width, height) in [
            (1280., 760.),
            (3840., 2120.),
            (5120., 2850.),
            (7680., 4280.),
        ] {
            assert!(auto_percent(width, height) <= super::largest_fitting(width, height));
        }
    }

    #[test]
    fn steps_hold_at_the_ends() {
        assert_eq!(step(100, 1), 110);
        assert_eq!(step(100, -1), 90);
        assert_eq!(step(300, 1), 300);
        assert_eq!(step(50, -1), 50);
        assert_eq!(step(133, 1), 150);
    }

    #[test]
    fn only_auto_and_the_steps_are_read() {
        assert_eq!(Setting::parse(r#"{"zoom": "auto"}"#), Some(Setting::Auto));
        assert_eq!(
            Setting::parse(r#"{"zoom": 125}"#),
            Some(Setting::Percent(125))
        );
        assert_eq!(Setting::parse(r#"{"zoom": 133}"#), Some(Setting::Auto));
        assert_eq!(Setting::parse(r#"{"zoom": "125"}"#), Some(Setting::Auto));
        assert_eq!(Setting::parse(r#"{"zoom": 1.5}"#), Some(Setting::Auto));
        assert_eq!(Setting::parse("{}"), Some(Setting::Auto));
        assert_eq!(Setting::parse("not JSON"), None);
        assert_eq!(Setting::of(Some(125)), Setting::Percent(125));
        assert_eq!(Setting::of(Some(133)), Setting::Auto);
        assert_eq!(Setting::of(None), Setting::Auto);
    }
}
