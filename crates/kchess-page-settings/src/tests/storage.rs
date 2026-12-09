//! Settings → Storage: the endgame tablebases' and the speech model's downloads with their
//! progress, cancelling and failing, a disk short of room, and the destructive actions, each
//! asking first.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use kchess_contracts::calls;
use kchess_contracts::types::{TablebasePhase, TablebaseProgress};
use kchess_contracts::voice::{Phase, Progress};
use kchess_ui_app::core::CoreEvent;

use super::{Section, TABLEBASE_BYTES, open, open_with, tablebases, voice_model};

const MB: u64 = 1024 * 1024;

/// The tablebases' row as it reads now.
fn tablebase_row(settings: &mut super::Settings) -> String {
    settings.label("storage-tablebases").unwrap_or_default()
}

/// Clear local scores asks first, then says they were cleared; a failure says why.
#[gpui_kit::test]
fn clearing_local_scores_asks_first(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script.answer::<calls::ClearRuns>(());
    });
    settings.show(Section::Storage);
    let page = settings.page.clone();
    let note = move |settings: &mut super::Settings| {
        settings
            .app
            .cx()
            .update(|cx| page.read(cx).runs_note.clone())
            .map(|note| note.to_string())
    };
    settings.click("data-clear-runs");
    settings.cancel();
    assert_eq!(settings.script.count::<calls::ClearRuns>(), 0);
    settings.click("data-clear-runs");
    settings.confirm("Clear");
    assert_eq!(settings.script.count::<calls::ClearRuns>(), 1);
    assert_eq!(
        note(&mut settings).as_deref(),
        Some("Local scores and progress cleared")
    );

    settings
        .script
        .fail::<calls::ClearRuns>("The profile is read-only.");
    settings.click("data-clear-runs");
    settings.confirm("Clear");
    assert_eq!(
        note(&mut settings).as_deref(),
        Some("The profile is read-only.")
    );
}

