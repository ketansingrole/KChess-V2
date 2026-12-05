//! The `Updates` entity as Settings drives it, in the tests' app, and the release key the app
//! carries. What an update is, fetched, checked and installed, is tested in `kchess-updater`.

use super::{Package, Release, asset_name};
use std::io::{Read as _, Write as _};

#[test]
fn the_release_key_file_holds_one_key_or_none() {
    let committed = include_str!("../../update-key.pub");
    let has_key_line = committed
        .lines()
        .any(|line| !line.trim().is_empty() && !line.trim().starts_with('#'));
    assert_eq!(super::update_key().is_some(), has_key_line);
}

/// A server whose `n`th request is answered with `answers[n]` (the last one from then on):
/// its base URL, and how many requests it heard.
fn answers(
    answers: Vec<(&'static str, Vec<u8>)>,
) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let heard = std::sync::Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                request.push(byte[0]);
            }
            let count = heard.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let (status, body) = &answers[count.min(answers.len() - 1)];
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(body);
            let _ = stream.set_read_timeout(Some(kchess_testkit::HANG_UP_WAIT));
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        }
    });
    (base, asked)
}

/// **Download** on an offered update starts it: here, a build with no download folder says so
/// rather than leaving the button doing nothing.
#[gpui_kit::test]
fn download_starts_the_offered_update(cx: &mut gpui_kit::TestAppContext) {
    use super::{Phase, UpdatesHandle};
    let mut app = crate::e2e::Harness::start(cx);
    let package = Package::for_platform().unwrap();
    let name = asset_name("2026.11.9", package).unwrap();
    let release: Release = serde_json::from_value(serde_json::json!({
        "tag_name": "v2026.11.9",
        "assets": [{ "name": name, "browser_download_url": "http://127.0.0.1:9/pkg", "size": 1 }],
    }))
    .unwrap();
    let (phase, error) = app.with_window(|_, cx| {
        let updates = cx.global::<UpdatesHandle>().0.clone();
        updates.update(cx, |updates, cx| {
            updates.workspace = None;
            updates.release = Some(release);
            updates.phase = Phase::Available;
            updates.download(cx);
            (updates.phase, updates.error.clone())
        })
    });
    assert_eq!(phase, Phase::Error);
    assert_eq!(
        error.as_deref(),
        Some("KChess has no private folder to download the update to")
    );
}

/// A release offering `version` for this platform's package, as the feed answers it.
fn release_json(version: &str) -> serde_json::Value {
    let package = Package::for_platform().unwrap();
    let name = asset_name(version, package).unwrap();
    serde_json::json!({
        "tag_name": format!("v{version}"),
        "assets": [{ "name": name, "browser_download_url": "http://127.0.0.1:9/pkg", "size": 1 }],
    })
}

/// A release offering `version` for this platform's package.
fn release_of(version: &str) -> Release {
    serde_json::from_value(release_json(version)).unwrap()
}

/// After an install failed, its download was kept; a check that then found a newer release
/// offered it, while quitting still installed the old download.
#[gpui_kit::test]
fn a_newer_release_replaces_a_download_whose_install_failed(cx: &mut gpui_kit::TestAppContext) {
    use super::{Phase, UpdatesHandle};
    let mut app = crate::e2e::Harness::start(cx);
    let (version, phase, staged) = app.with_window(|_, cx| {
        let updates = cx.global::<UpdatesHandle>().0.clone();
        updates.update(cx, |updates, cx| {
            // The running app, older than both releases whatever this build's version is.
            updates.current = "2026.11.0".into();
            updates.version = Some("2026.11.8".into());
            updates.staged = Some(std::path::PathBuf::from("/nonexistent/KChess-2026.11.8"));
            updates.phase = Phase::Error;
            updates.found(release_of("2026.11.9"), cx);
            (
                updates.version.clone(),
                updates.phase,
                updates.staged.clone(),
            )
        })
    });
    // Offered, and its download started (`updates_download_once_found`), not the old one ready.
    assert_eq!(version.as_deref(), Some("2026.11.9"));
    assert_ne!(phase, Phase::Downloaded);
    assert_eq!(staged, None);
}

/// The same release found again after a failed install is ready to install, not downloaded
/// again; retrying then installs it.
#[gpui_kit::test]
fn a_failed_install_is_retried_from_its_download(cx: &mut gpui_kit::TestAppContext) {
    use super::{Phase, UpdatesHandle};
    let mut app = crate::e2e::Harness::start(cx);
    let (retries, phase, staged) = app.with_window(|_, cx| {
        let updates = cx.global::<UpdatesHandle>().0.clone();
        updates.update(cx, |updates, cx| {
            // The running app, older than the release whatever this build's version is.
            updates.current = "2026.11.0".into();
            updates.version = Some("2026.11.9".into());
            updates.staged = Some(std::path::PathBuf::from("/nonexistent/KChess-2026.11.9"));
            updates.phase = Phase::Error;
            let retries = updates.retries_install();
            updates.found(release_of("2026.11.9"), cx);
            (retries, updates.phase, updates.staged.is_some())
        })
    });
    assert!(retries);
    assert_eq!(phase, Phase::Downloaded);
    assert!(staged);
}

/// What `download` says in a build with no download folder, as the tests' app is: proof that a
/// download started.
const NO_FOLDER: &str = "KChess has no private folder to download the update to";

/// The tests' app checking `feed` as an older KChess, with nowhere to download to.
fn checking(app: &mut crate::e2e::Harness, feed: String) -> gpui_kit::Entity<super::Updates> {
    let updates = app.with_window(|_, cx| cx.global::<super::UpdatesHandle>().0.clone());
    app.cx.update(|cx| {
        updates.update(cx, |updates, cx| {
            updates.feed = Some(feed);
            updates.workspace = None;
            updates.current = "2026.11.0".into();
            cx.notify();
        });
    });
    updates
}

/// A check at login, before the network was up, failed and was not tried again for six hours,
/// so the update waited for **Download update**. It is now tried again after a minute, then
/// after five and fifteen, and then waits for the six-hourly check.
#[gpui_kit::test]
fn a_failed_check_is_tried_again_soon(cx: &mut gpui_kit::TestAppContext) {
    use super::{CHECK_AGAIN_AFTER, Phase};
    use std::sync::atomic::Ordering::SeqCst;
    let mut app = crate::e2e::Harness::start(cx);
    let release = release_json("2026.11.9").to_string().into_bytes();
    let (feed, asked) = answers(vec![("404 Not Found", Vec::new()), ("200 OK", release)]);
    let updates = checking(&mut app, feed);
    app.cx
        .update(|cx| updates.update(cx, |updates, cx| updates.check(cx)));
    app.wait_for("the failed check", |_, cx| {
        updates.read(cx).phase == Phase::Error
    });
    assert_eq!(asked.load(SeqCst), 1);
    app.cx.executor().advance_clock(CHECK_AGAIN_AFTER[0]);
    app.wait_for("the update's download", |_, cx| {
        updates.read(cx).error.as_deref() == Some(NO_FOLDER)
    });
    assert_eq!(asked.load(SeqCst), 2);

    // A feed that keeps failing is asked once after each wait, and then left to the next
    // six-hourly check.
    let (feed, asked) = answers(vec![("404 Not Found", Vec::new())]);
    let updates = checking(&mut app, feed);
    app.cx.update(|cx| {
        updates.update(cx, |updates, cx| {
            updates.failed_checks = 0;
            updates.phase = Phase::Idle;
            updates.check(cx);
        })
    });
    for (tries, wait) in CHECK_AGAIN_AFTER.iter().enumerate() {
        app.wait_for("a failed check", |_, cx| {
            updates.read(cx).phase == Phase::Error && asked.load(SeqCst) == tries + 1
        });
        app.cx.executor().advance_clock(*wait);
    }
    app.wait_for("the last failed check", |_, cx| {
        updates.read(cx).phase == Phase::Error && asked.load(SeqCst) == CHECK_AGAIN_AFTER.len() + 1
    });
    app.cx.executor().advance_clock(CHECK_AGAIN_AFTER[2] * 2);
    app.cx.run_until_parked();
    assert_eq!(
        updates.read_with(&app.cx, |updates, _| updates.phase),
        Phase::Error
    );
    assert_eq!(asked.load(SeqCst), CHECK_AGAIN_AFTER.len() + 1);
}

/// **Check for updates** found the update and left it at **Download update**, although
/// updates download in the background: only an automatic check downloaded.
#[gpui_kit::test]
fn updates_download_once_found(cx: &mut gpui_kit::TestAppContext) {
    let mut app = crate::e2e::Harness::start(cx);
    let release = release_json("2026.11.9").to_string().into_bytes();
    let (feed, _) = answers(vec![("200 OK", release)]);
    let updates = checking(&mut app, feed);
    app.open_settings("Updates");
    app.click("update-check");
    app.wait_for("the update's download", |_, cx| {
        updates.read(cx).error.as_deref() == Some(NO_FOLDER)
    });
}

/// Turning on background downloads while an update waits for **Download update** starts its
/// download; another setting changed meanwhile does not.
///
/// The update is found by the automatic check that the first settings change starts. The test
/// used to hand it to `found` while that check was still asking an unreachable feed, and the
/// check's late failure replaced **Download update** with an error (Stress, 2026-11-22).
#[gpui_kit::test]
fn turning_on_background_downloads_downloads_the_waiting_update(cx: &mut gpui_kit::TestAppContext) {
    use super::Phase;
    let mut app = crate::e2e::Harness::start(cx);
    let release = release_json("2026.11.9").to_string().into_bytes();
    let (feed, _) = answers(vec![("200 OK", release)]);
    let updates = checking(&mut app, feed);
    let set = |app: &mut crate::e2e::Harness,
               change: fn(&mut kchess_contracts::types::Settings)| {
        app.cx.update(|cx| crate::settings::change(cx, change));
        app.cx.run_until_parked();
    };
    set(&mut app, |settings| {
        settings.frontend.update_auto_download = false
    });
    app.wait_for("the check's answer", |_, cx| {
        updates.read(cx).phase != Phase::Checking
    });
    assert_eq!(
        updates.read_with(&app.cx, |updates, _| updates.phase),
        Phase::Available
    );
    set(&mut app, |settings| {
        settings.frontend.sound_enabled = !settings.frontend.sound_enabled
    });
    assert_eq!(
        updates.read_with(&app.cx, |updates, _| updates.phase),
        Phase::Available
    );
    set(&mut app, |settings| {
        settings.frontend.update_auto_download = true
    });
    assert_eq!(
        updates
            .read_with(&app.cx, |updates, _| updates.error.clone())
            .as_deref(),
        Some(NO_FOLDER)
    );
}

/// Restart and install first shows what the update brings, from its release's notes and those
/// of the releases it skips, newest first; Cancel leaves it; installing marks the notes read, so
/// the restart does not show them again; and once the box turns the notes off, restarting asks
/// plainly.
#[gpui_kit::test]
fn restarting_shows_what_the_update_brings_first(cx: &mut gpui_kit::TestAppContext) {
    use super::{Phase, UpdatesHandle};
    let mut app = crate::e2e::Harness::start(cx);
    let mut json = release_json("2026.11.9");
    json["published_at"] = "2026-11-22T10:00:00Z".into();
    json["body"] = "Faster boards.\n\n### Added\n\n- You can flip the board with F.\n\n\
        ### Fixed\n\n- Clocks no longer skip.\n"
        .into();
    let release: Release = serde_json::from_value(json).unwrap();
    let mut earlier = release_json("2026.11.5");
    earlier["body"] = "Quieter clocks.\n\n### Fixed\n\n- The clock ticks softly.\n".into();
    let earlier: Release = serde_json::from_value(earlier).unwrap();
    app.with_window(|_, cx| {
        // The notes last read were this app's, older than the update.
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::WhatsNewSeen(Some("2026.11.0".to_string())),
        );
        let updates = cx.global::<UpdatesHandle>().0.clone();
        updates.update(cx, |updates, cx| {
            updates.current = "2026.11.0".into();
            updates.version = Some("2026.11.9".into());
            updates.release = Some(release);
            updates.skipped = Some(("2026.11.9".into(), vec![earlier]));
            updates.phase = Phase::Downloaded;
            cx.notify();
        });
    });
    let notes = app.with_window(|_, cx| cx.global::<UpdatesHandle>().0.read(cx).notes());
    assert_eq!(
        notes
            .iter()
            .map(|notes| notes.version.as_str())
            .collect::<Vec<_>>(),
        ["2026.11.9", "2026.11.5"]
    );
    assert_eq!(notes[0].date.as_deref(), Some("2026-11-22"));
    assert_eq!(notes[0].items.len(), 2);

    app.open_settings("Updates");
    app.click("update-install");
    assert_eq!(
        app.find(("whats-new-release", 0usize)).label(),
        Some("KChess 2026.11.9")
    );
    assert_eq!(
        app.find(("whats-new-summary", 0usize)).label(),
        Some("Faster boards.")
    );
    assert_eq!(
        app.find(("whats-new-release", 1usize)).label(),
        Some("KChess 2026.11.5")
    );
    app.click("whats-new-cancel");
    app.wait_gone("whats-new");
    assert_eq!(
        app.with_window(|_, cx| cx.global::<UpdatesHandle>().0.read(cx).phase),
        Phase::Downloaded,
        "Cancel leaves the update ready"
    );
    let seen = |app: &mut crate::e2e::Harness| -> Option<String> {
        app.cx
            .update(|cx| crate::prefs::get(cx).whats_new_seen.clone())
    };
    assert_ne!(
        seen(&mut app).as_deref(),
        Some("2026.11.9"),
        "Cancel reads nothing"
    );

    app.click("update-install");
    app.click("whats-new-install");
    app.wait_gone("whats-new");
    assert_eq!(
        seen(&mut app).as_deref(),
        Some("2026.11.9"),
        "the notes read before installing are not shown after the restart"
    );
    app.with_window(|_, cx| {
        let updates = cx.global::<UpdatesHandle>().0.clone();
        updates.update(cx, |updates, cx| {
            updates.phase = Phase::Downloaded;
            cx.notify();
        });
    });

    app.click("update-install");
    app.click("whats-new-skip");
    app.wait_for_saved("updateShowNotes", serde_json::json!(false));
    app.click("whats-new-cancel");
    app.wait_gone("whats-new");
    app.click("update-install");
    app.find("ok");
    assert!(
        !app.shows("whats-new"),
        "the notes stay off: the plain question"
    );
}
/// Once the update is downloaded, the notes of the releases it skips are asked for once, from
/// the feed's recent releases.
#[gpui_kit::test]
fn the_skipped_releases_notes_are_fetched_once(cx: &mut gpui_kit::TestAppContext) {
    use std::sync::atomic::Ordering::SeqCst;
    let mut app = crate::e2e::Harness::start(cx);
    let mut skipped = release_json("2026.11.5");
    skipped["body"] = "Quieter clocks.\n".into();
    let list = serde_json::json!([
        release_json("2026.11.9"),
        skipped,
        release_json("2026.11.0")
    ]);
    let (feed, asked) = answers(vec![("200 OK", list.to_string().into_bytes())]);
    let updates = checking(&mut app, feed);
    app.cx.update(|cx| {
        updates.update(cx, |updates, cx| {
            updates.version = Some("2026.11.9".into());
            updates.release = Some(release_of("2026.11.9"));
            updates.fetch_skipped(cx);
        })
    });
    app.wait_for("the skipped releases", |_, cx| {
        updates.read(cx).skipped.is_some()
    });
    assert_eq!(
        updates.read_with(&app.cx, |updates, _| updates
            .notes()
            .into_iter()
            .map(|notes| notes.version)
            .collect::<Vec<_>>()),
        ["2026.11.5"],
        "the update's own release has no notes here"
    );
    app.cx
        .update(|cx| updates.update(cx, |updates, cx| updates.fetch_skipped(cx)));
    app.cx.run_until_parked();
    assert_eq!(asked.load(SeqCst), 1, "asked once for each update");
}
