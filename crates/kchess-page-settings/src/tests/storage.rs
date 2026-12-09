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

/// A download shows how far it has come as the core reports it, with Cancel; once done the
/// tablebases are listed with what they take, and Delete.
#[gpui_kit::test]
fn a_tablebase_download_shows_its_progress_then_the_tablebases(cx: &mut gpui_kit::TestAppContext) {
    let done = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let (read, install) = (done.clone(), done.clone());
        script
            .on::<calls::TablebaseStatus>(move |_| {
                let mut status = tablebases(0);
                if read.load(Ordering::SeqCst) {
                    status = tablebases(TABLEBASE_BYTES);
                    status.installed = true;
                }
                Ok(status)
            })
            .on::<calls::TablebaseInstall>(move |_| {
                install.store(true, Ordering::SeqCst);
                let mut status = tablebases(TABLEBASE_BYTES);
                status.installed = true;
                Ok(status)
            })
            .answer::<calls::TablebaseCancel>(());
    });
    settings.show(Section::Storage);
    let held = settings.script.hold::<calls::TablebaseInstall>();
    settings.click("storage-tablebases-download");
    assert_eq!(
        tablebase_row(&mut settings),
        "Endgame tablebases, Downloading… 0 B of 938 MB"
    );
    settings.core_sends(CoreEvent::TablebaseProgress(TablebaseProgress {
        phase: TablebasePhase::Downloading,
        received: 469 * MB,
        total: TABLEBASE_BYTES,
        message: None,
    }));
    assert_eq!(
        tablebase_row(&mut settings),
        "Endgame tablebases, Downloading… 469 MB of 938 MB"
    );
    assert!(settings.shows("storage-tablebases-cancel"));
    held.release();
    settings.drawn(|_, _| ());
    assert_eq!(
        tablebase_row(&mut settings),
        "Endgame tablebases, Up to 5 pieces · 938 MB"
    );
    assert!(settings.shows("storage-tablebases-delete"));
    assert!(!settings.shows("storage-tablebases-download"));
}

/// Cancel asks the core to stop the download; its last report ends the progress shown, and what
/// it kept is offered to resume.
#[gpui_kit::test]
fn cancelling_a_tablebase_download_offers_to_resume(cx: &mut gpui_kit::TestAppContext) {
    let stopped = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let (read, cancel) = (stopped.clone(), stopped.clone());
        script
            .on::<calls::TablebaseStatus>(move |_| {
                Ok(tablebases(if read.load(Ordering::SeqCst) {
                    100 * MB
                } else {
                    0
                }))
            })
            .on::<calls::TablebaseCancel>(move |_| {
                cancel.store(true, Ordering::SeqCst);
                Ok(())
            })
            .answer::<calls::TablebaseInstall>(tablebases(100 * MB));
    });
    settings.show(Section::Storage);
    let held = settings.script.hold::<calls::TablebaseInstall>();
    settings.click("storage-tablebases-download");
    settings.click("storage-tablebases-cancel");
    assert_eq!(settings.script.count::<calls::TablebaseCancel>(), 1);
    settings.core_sends(CoreEvent::TablebaseProgress(TablebaseProgress {
        phase: TablebasePhase::Cancelled,
        received: 100 * MB,
        total: TABLEBASE_BYTES,
        message: None,
    }));
    held.release();
    settings.drawn(|_, _| ());
    assert!(!settings.shows("storage-tablebases-cancel"));
    assert_eq!(
        settings.label("storage-tablebases-download").as_deref(),
        Some("Resume")
    );
    assert!(
        !settings.shows("storage-tablebases-error"),
        "cancelling is no failure"
    );
}

/// A download that fails says why, and Download is offered again.
#[gpui_kit::test]
fn a_failed_tablebase_download_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script.fail::<calls::TablebaseInstall>("The server stopped sending.");
    });
    settings.show(Section::Storage);
    settings.click("storage-tablebases-download");
    assert!(settings.shows("storage-tablebases-error"));
    assert!(!settings.shows("storage-tablebases-cancel"));
    assert_eq!(
        settings.label("storage-tablebases-download").as_deref(),
        Some("Download")
    );
    // Shown again, Storage no longer shows the last failure.
    settings.show(Section::Sound);
    settings.show(Section::Storage);
    assert!(!settings.shows("storage-tablebases-error"));
}

/// A download another window started shows here as it goes, and its end here too.
#[gpui_kit::test]
fn another_windows_tablebase_download_shows_here(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Storage);
    settings.core_sends(CoreEvent::TablebaseProgress(TablebaseProgress {
        phase: TablebasePhase::Downloading,
        received: 200 * MB,
        total: TABLEBASE_BYTES,
        message: None,
    }));
    assert_eq!(
        tablebase_row(&mut settings),
        "Endgame tablebases, Downloading… 200 MB of 938 MB"
    );
    settings.core_sends(CoreEvent::TablebaseProgress(TablebaseProgress {
        phase: TablebasePhase::Failed,
        received: 200 * MB,
        total: TABLEBASE_BYTES,
        message: Some("No connection".into()),
    }));
    assert!(!settings.shows("storage-tablebases-cancel"));
    assert!(settings.shows("storage-tablebases-download"));
}

/// On a disk short of room a download asks first: Cancel starts nothing, Download anyway does.
#[gpui_kit::test]
fn a_download_on_a_full_disk_asks_first(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script.answer::<calls::TablebaseInstall>(tablebases(0));
    });
    settings
        .app
        .with_window(|_, cx| cx.set_global(kchess_ui_data::room::PinnedFreeSpace(100 * MB)));
    settings.show(Section::Storage);
    settings.click("storage-tablebases-download");
    assert!(settings.asking(), "Your disk is almost full");
    settings.cancel();
    assert_eq!(settings.script.count::<calls::TablebaseInstall>(), 0);
    settings.click("storage-tablebases-download");
    settings.confirm("Download anyway");
    assert_eq!(settings.script.count::<calls::TablebaseInstall>(), 1);
}

/// The speech model's download shows how far it has come; once installed its size is listed
/// with Delete, which asks first and offers the download again.
#[gpui_kit::test]
fn the_voice_model_downloads_with_its_progress_and_deletes(cx: &mut gpui_kit::TestAppContext) {
    let installed = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let (read, install, delete) = (installed.clone(), installed.clone(), installed.clone());
        script
            .on::<calls::VoiceModelStatus>(move |_| {
                let mut status = voice_model(read.load(Ordering::SeqCst));
                status.bytes = if status.installed { 48 * MB } else { 0 };
                Ok(status)
            })
            .on::<calls::VoiceModelInstall>(move |_| {
                install.store(true, Ordering::SeqCst);
                Ok(())
            })
            .on::<calls::VoiceModelDelete>(move |_| {
                delete.store(false, Ordering::SeqCst);
                Ok(())
            });
    });
    settings.show(Section::Storage);
    let held = settings.script.hold::<calls::VoiceModelInstall>();
    settings.click("storage-voice-download");
    settings.core_sends(CoreEvent::VoiceModelProgress(Progress {
        phase: Phase::Downloading,
        received: 10 * MB,
        total: Some(50 * MB),
    }));
    assert_eq!(
        settings.label("storage-voice").as_deref(),
        Some("Voice input, Downloading… 10.0 MB of 50.0 MB")
    );
    assert!(!settings.shows("storage-voice-download"), "downloading");
    held.release();
    settings.drawn(|_, _| ());
    assert_eq!(
        settings.label("storage-voice").as_deref(),
        Some("Voice input, English speech model · 48.0 MB")
    );
    settings.click("storage-voice-delete");
    settings.cancel();
    assert_eq!(settings.script.count::<calls::VoiceModelDelete>(), 0);
    settings.click("storage-voice-delete");
    settings.confirm("Delete");
    assert_eq!(settings.script.count::<calls::VoiceModelDelete>(), 1);
    assert!(settings.shows("storage-voice-download"));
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

/// Reset counters, offered once something was counted, asks first and reads the counts again.
#[gpui_kit::test]
fn resetting_the_counters_asks_first(cx: &mut gpui_kit::TestAppContext) {
    let reset = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let (read, write) = (reset.clone(), reset.clone());
        script
            .on::<calls::Usage>(move |_| {
                let requests = if read.load(Ordering::SeqCst) { 0 } else { 12 };
                Ok(serde_json::from_value(serde_json::json!({
                    "accounts": {
                        "": { "total": { "bytesIn": 4096, "requests": requests }, "byKind": {} }
                    },
                    "storage": {},
                    "dbBytes": 0,
                }))
                .expect("a usage report"))
            })
            .on::<calls::ResetUsage>(move |_| {
                write.store(true, Ordering::SeqCst);
                Ok(())
            });
    });
    settings.show(Section::Storage);
    let downloaded = settings.label("storage-downloaded").unwrap_or_default();
    assert!(downloaded.contains("12 requests"), "{downloaded}");
    assert!(settings.enabled("data-reset-usage"));
    settings.click("data-reset-usage");
    settings.cancel();
    assert_eq!(settings.script.count::<calls::ResetUsage>(), 0);
    settings.click("data-reset-usage");
    settings.confirm("Reset");
    assert_eq!(settings.script.count::<calls::ResetUsage>(), 1);
    assert!(!settings.enabled("data-reset-usage"), "nothing counted now");
}

/// Clean up that fails keeps the files' row and says why.
#[gpui_kit::test]
fn a_failed_clean_up_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script
            .answer::<calls::LeftoverSize>(3 * MB)
            .fail::<calls::RemoveLeftovers>("A file is in use.");
    });
    settings.show(Section::Storage);
    settings.click("storage-leftovers-remove");
    settings.confirm("Clean up");
    assert!(settings.shows("storage-leftovers-error"));
    assert!(settings.enabled("storage-leftovers-remove"));
}

/// The list's headline adds up everything listed, and each part of the bar names its row.
#[gpui_kit::test]
fn storage_adds_up_what_kchess_keeps(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script
            .answer::<calls::ProfileSize>(300 * MB)
            .answer::<calls::LeftoverSize>(100 * MB)
            .answer::<calls::TablebaseStatus>(tablebases(TABLEBASE_BYTES / 2));
    });
    settings.show(Section::Storage);
    let total = settings.label("storage-total").unwrap_or_default();
    // The tablebases are in the profile too: 469 MB of them, the leftovers' 100 MB, and the
    // rest of the profile's files.
    assert_eq!(total, "KChess uses 569 MB");
    let mut parts = Vec::new();
    for index in 0..3usize {
        if settings.shows(("storage-segment", index)) {
            parts.extend(settings.label(("storage-segment", index)));
        }
    }
    assert_eq!(
        parts,
        ["Endgame tablebases", "Files from earlier versions"],
        "the profile's other files are not more than what has a row"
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
