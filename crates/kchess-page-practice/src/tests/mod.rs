//! The Practice page over a scripted core, in a shell holding only it (`PageWindow`), driven as
//! a person would: each tab drawn, its drill started, answered right and wrong, finished, and
//! what the page asked of the core read back. The app's end-to-end tests
//! (`apps/gpui/src/e2e/practice.rs`) drive the same over a real core.

mod drills;
mod guess;
mod mistakes;
mod repertoire;

use std::time::Duration;

use gpui_kit::Pixels;
use kchess_contracts::calls;
use kchess_contracts::types::{Library, RunKind, RunSaved, RunSummary};
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::{PageTab as _, PageView as _};
use serde_json::json;

use super::{PracticePage, Tab};

/// The page as its tests drive it.
pub(super) struct Practice {
    driver: PageWindow<PracticePage>,
}

impl std::ops::Deref for Practice {
    type Target = PageWindow<PracticePage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Practice {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.))
}

/// A drill's saved runs: `best` as the best of `variant`.
pub(super) fn summary(kind: RunKind, variant: &str, best: f64) -> RunSummary {
    serde_json::from_value(json!({
        "kind": kind, "best": { variant: { "score": best, "playedAt": 0 } },
        "recent": [], "total": 1,
    }))
    .expect("a summary")
}

/// Practice at `tab`, shown, over a scripted core whose drills have no runs saved yet; `script`
/// says what else the core answers before the page is made.
pub(super) fn open(
    cx: &mut gpui_kit::TestAppContext,
    tab: Tab,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Practice {
    open_with(cx, tab, &Library::default(), script)
}

/// `open`, with the studies and the rest of `library` saved.
pub(super) fn open_with(
    cx: &mut gpui_kit::TestAppContext,
    tab: Tab,
    library: &Library,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Practice {
    let (mut app, core) = Started::scripted(cx);
    core.answer::<calls::SetViewPreference>(())
        .on::<calls::RunSummary>(|call| Ok(summary(call.kind, "none", 0.)))
        .on::<calls::SaveRun>(|call| {
            Ok(RunSaved {
                summary: summary(call.run.kind, &call.run.variant, call.run.score),
                is_best: true,
            })
        });
    script(&core);
    app.with_window(|_, cx| {
        crate::studies::init(library, cx);
        tab.store(cx);
    });
    app.cx().run_until_parked();
    let mut driver = PageWindow::open(app, core, size(), PracticePage::new);
    driver.show();
    Practice { driver }
}

impl Practice {
    /// Let `time` pass on GPUI's clock.
    pub(super) fn after(&mut self, time: Duration) {
        self.wait(time);
    }

    /// The tab shown.
    pub(super) fn tab(&mut self) -> Tab {
        self.read_with(|_, cx| Tab::stored(cx))
    }
}

