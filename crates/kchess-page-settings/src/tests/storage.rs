//! Settings → Storage: the endgame tablebases' and the speech model's downloads with their
//! progress, cancelling and failing, a disk short of room, and the destructive actions, each
//! asking first.

use std::sync::atomic::Ordering;

use kchess_contracts::calls;

use super::{Section, open_with};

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
            .map(|note| kchess_ui::text::said(&note))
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

#[gpui_kit::test]
fn deleting_all_data_asks_first_return_never_confirms_and_then_quits(
    cx: &mut gpui_kit::TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;
    use std::sync::atomic::AtomicUsize;
    static QUITS: AtomicUsize = AtomicUsize::new(0);
    let mut settings = open_with(cx, |script| {
        script.answer::<calls::DeleteAllData>(());
    });
    settings.app.with_window(|_, cx| {
        cx.set_global(crate::host::Host {
            quit: Some(|_| {
                QUITS.fetch_add(1, Ordering::SeqCst);
            }),
            ..Default::default()
        })
    });
    settings.show(Section::Storage);
    settings.click("data-delete-all");
    assert!(settings.asking());
    settings.cancel();
    assert_eq!(settings.script.count::<calls::DeleteAllData>(), 0);

    settings.click("data-delete-all");
    settings.drawn(|window, cx| window.press("enter", cx));
    settings.app.cx().run_until_parked();
    assert_eq!(settings.script.count::<calls::DeleteAllData>(), 0);
    assert_eq!(QUITS.load(Ordering::SeqCst), 0);

    if !settings.asking() {
        settings.click("data-delete-all");
    }
    settings.confirm("Delete all data");
    assert_eq!(settings.script.count::<calls::DeleteAllData>(), 1);
    assert_eq!(QUITS.load(Ordering::SeqCst), 1);
}

#[gpui_kit::test]
fn a_failed_delete_all_data_says_why_and_does_not_quit(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script.fail::<calls::DeleteAllData>(
            "Could not remove KChess's key from the system keychain. Unlock it and try again.",
        );
    });
    settings.show(Section::Storage);
    settings.click("data-delete-all");
    settings.confirm("Delete all data");
    assert_eq!(settings.script.count::<calls::DeleteAllData>(), 1);
    assert_eq!(settings.notifications(), 1);
}

#[gpui_kit::test]
fn the_speech_model_row_follows_a_download_from_any_window(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::events::CoreEvent;
    use kchess_contracts::types::ProfileArea;
    use kchess_contracts::voice::{Phase, Progress};
    use kchess_ui_app::core::{AppCore, ClientEvent};
    let mut settings = open_with(cx, |_| {});
    settings.show(Section::Storage);
    let asked = settings.script.count::<calls::VoiceModelStatus>();
    let progress = Progress {
        phase: Phase::Downloading,
        received: 5,
        total: Some(10),
    };
    settings.app.cx().update(|cx| {
        let events = cx.global::<AppCore>().events.clone();
        events.update(cx, |_, cx| {
            cx.emit(ClientEvent::Event(CoreEvent::VoiceModelProgress(
                progress.clone(),
            )))
        });
    });
    settings.drawn(|_, _| ());
    let page = settings.page.clone();
    let shown = settings
        .app
        .cx()
        .update(|cx| page.read(cx).voice_model.clone())
        .expect("the model's status");
    assert!(shown.busy);
    assert_eq!(shown.progress, Some(progress));

    settings
        .app
        .cx()
        .executor()
        .advance_clock(std::time::Duration::from_secs(30));
    settings.drawn(|_, _| ());
    assert_eq!(
        settings.script.count::<calls::VoiceModelStatus>(),
        asked,
        "nothing asks again while the download goes on"
    );

    settings
        .script
        .answer::<calls::VoiceModelStatus>(kchess_contracts::voice::Status {
            installed: true,
            bytes: 200,
            busy: false,
            progress: None,
        });
    let script = settings.script.clone();
    settings
        .app
        .cx()
        .update(|cx| script.changed_elsewhere(cx, vec![ProfileArea::VoiceModel]));
    settings.drawn(|_, _| ());
    let installed = settings
        .app
        .cx()
        .update(|cx| page.read(cx).voice_model.clone())
        .expect("the model's status");
    assert!(installed.installed && !installed.busy);
}
