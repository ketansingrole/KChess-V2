//! The downloaded puzzle database: its state as the core reports it
//! (`puzzleDbStatus`, `puzzledb:progress`), downloading, cancelling and deleting it, and the card
//! that shows it on Puzzles, and its row in Settings → Storage.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_ui::space;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use kchess_ui_app::log::ResultExt as _;

use crate::core::{AppCore, ClientEvent, CoreEvent};
use crate::theme::{Palette, radii};
use crate::widgets::{self, format_bytes};
use kchess_contracts::types::{PuzzleDbPhase, PuzzleDbProgress, PuzzleDbStatus};
use kchess_ui::icon;
use kchess_ui_app::live::Live;

pub struct PuzzleDb {
    /// The database's state as the profile keeps it, read again whenever it changes.
    status: Entity<Live<calls::PuzzleDbStatus>>,
    progress: Option<PuzzleDbProgress>,
    /// Why the last download or delete failed, until the next one.
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

/// How views reach the database: `cx.global::<PuzzleDbHandle>().0`.
#[derive(Clone)]
pub struct PuzzleDbHandle(pub Entity<PuzzleDb>);

impl Global for PuzzleDbHandle {}

pub fn init(cx: &mut App) {
    let events = cx.global::<AppCore>().events.clone();
    let status = Live::new(calls::PuzzleDbStatus {}, "puzzle-db", cx);
    let db = cx.new(|cx: &mut Context<PuzzleDb>| PuzzleDb {
        status: status.clone(),
        progress: None,
        error: None,
        _subscriptions: vec![
            cx.observe(&status, |_, _, cx| cx.notify()),
            cx.subscribe(&events, |this, _, event: &ClientEvent, cx| {
                if let ClientEvent::Event(CoreEvent::PuzzleDbProgress(progress)) = event {
                    this.progressed(progress, cx);
                }
            }),
        ],
    });
    cx.set_global(PuzzleDbHandle(db));
}

impl PuzzleDb {
    /// The database's state, as last read; nothing downloaded until the first read answers.
    pub fn status<'a>(&self, cx: &'a App) -> &'a PuzzleDbStatus {
        static NONE: std::sync::LazyLock<PuzzleDbStatus> =
            std::sync::LazyLock::new(PuzzleDbStatus::default);
        self.status.read(cx).value().unwrap_or(&NONE)
    }

    pub fn installed(&self, cx: &App) -> bool {
        self.status(cx).installed
    }

    /// Show `busy` as the profile's state until it is read again: another window's download,
    /// for the tests.
    #[doc(hidden)]
    #[cfg(any(test, feature = "test-support"))]
    pub fn show_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        self.status.update(cx, |status, cx| {
            status.edit(|status| status.busy = busy, cx)
        });
    }

    /// A download's progress, whichever window started it.
    fn progressed(&mut self, progress: &PuzzleDbProgress, cx: &mut Context<Self>) {
        // A download that ended is no longer running, whatever an earlier status read said, and
        // a read still on its way is out of date: a window that had read it busy kept showing
        // it downloading, with a Cancel that did nothing, after the window that started it
        // closed or it failed. An end leaves no progress, as the download's answer does: the
        // two come on their own channels, and an end heard after the answer once left it on
        // the card for good (Linux CI, 2026-11-26).
        if progress.phase.is_terminal() {
            self.progress = None;
            self.status.update(cx, |status, cx| {
                status.edit(|status| status.busy = false, cx);
                status.refresh(cx);
            });
        } else {
            self.progress = Some(progress.clone());
        }
        cx.notify();
    }

    /// Read the database's state again (a page was shown): the failure of the last download or
    /// delete is no longer shown.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.status.update(cx, |status, cx| status.refresh(cx));
        cx.notify();
    }

    /// Shows the profile's state as a download or delete left it.
    fn adopt(&mut self, status: PuzzleDbStatus, cx: &mut Context<Self>) {
        self.status.update(cx, |live, cx| live.adopt(status, cx));
    }

    fn failed(&mut self, cause: &kchess_contracts::CoreError) {
        self.error = Some(crate::loading::failure("puzzle-db", cause));
    }

    fn install(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.progress = Some(PuzzleDbProgress {
            phase: PuzzleDbPhase::Downloading,
            received: 0,
            kept: 0,
            total: None,
            message: None,
        });
        cx.notify();
        let install = cx.global::<AppCore>().request(calls::PuzzleDbInstall {});
        // gpui-lints: allow(unguarded_answer) one install at a time: `progress` hides the button until it ends
        cx.spawn(async move |this, cx| {
            let result = install.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(status) => this.adopt(status, cx),
                    Err(cause) => this.failed(&cause),
                }
                let ended = this.progress.as_ref().is_none_or(|progress| {
                    matches!(
                        progress.phase,
                        PuzzleDbPhase::Done | PuzzleDbPhase::Cancelled
                    )
                });
                if ended || this.error.is_none() {
                    this.progress = None;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        let cancel = cx.global::<AppCore>().request(calls::PuzzleDbCancel {});
        cx.background_executor()
            .spawn(async move {
                cancel.await.warn_on_err();
            })
            .detach();
    }

    fn ask_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let db = cx.entity().downgrade();
        crate::widgets::confirm_danger(
            window,
            cx,
            "Delete the puzzle database?",
            "This removes the puzzles stored on this computer. Storm, Streak, Rush and offline puzzles stop working until you download it again. Your scores are kept.",
            "Delete",
            move |_, cx| {
                db.update(cx, |db, cx| db.delete(cx)).ok();
            },
        );
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        let delete = cx.global::<AppCore>().request(calls::PuzzleDbDelete {});
        // gpui-lints: allow(unguarded_answer) a delete the person asked for; its answer is the database's status, never stale
        cx.spawn(async move |this, cx| {
            let result = delete.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(status) => {
                        this.adopt(status, cx);
                        this.progress = None;
                    }
                    Err(cause) => this.failed(&cause),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The failure shown: the last download's or delete's, or else the last read's.
    fn shown_error(&self, cx: &App) -> Option<SharedString> {
        self.error
            .clone()
            .map(Into::into)
            .or_else(|| self.status.read(cx).error().cloned())
    }

    /// How far the download has come, as a bar's share and in words.
    pub fn progress_line(&self) -> (Option<f32>, String) {
        let progress = self.progress.clone().unwrap_or(PuzzleDbProgress {
            phase: PuzzleDbPhase::Downloading,
            received: 0,
            kept: 0,
            total: None,
            message: None,
        });
        let received = progress.received as f64;
        let total = progress.total.map(|total| total as f64);
        let text = match progress.phase {
            PuzzleDbPhase::Importing => "Saving puzzles…".to_string(),
            PuzzleDbPhase::Failed => progress
                .message
                .unwrap_or_else(|| "The download failed".to_string()),
            PuzzleDbPhase::Downloading | PuzzleDbPhase::Done | PuzzleDbPhase::Cancelled => format!(
                "Downloading… {}{}",
                format_bytes(received),
                total
                    .map(|total| format!(" of {}", format_bytes(total)))
                    .unwrap_or_default()
            ),
        };
        let kept = progress.kept as f64;
        let share = total
            .filter(|total| *total > 0.)
            .map(|total| (received / total).min(1.) as f32);
        let text = if kept > 0. {
            format!(
                "{text} · {} picked so far",
                widgets::format_counted(kept, "puzzle", "puzzles")
            )
        } else {
            text
        };
        (share, text)
    }

    /// "100,000 puzzles · 96 MB on disk · downloaded 11/2/2026".
    fn installed_line(&self, cx: &App) -> String {
        let status = self.status(cx);
        let mut line = format!(
            "{} · {} on disk",
            widgets::format_counted(status.count as f64, "puzzle", "puzzles"),
            format_bytes(status.bytes as f64)
        );
        if let Some(day) = status
            .imported_at
            .and_then(|at| crate::dates::local(at as f64))
        {
            line.push_str(&format!(" · downloaded {}", day.strftime("%-m/%-d/%Y")));
        }
        line
    }

    /// Whether a download runs: the card then shows its progress and Cancel.
    pub fn busy(&self, cx: &App) -> bool {
        self.status(cx).busy
            || self
                .progress
                .as_ref()
                .is_some_and(|progress| !progress.phase.is_terminal())
    }
}

/// About what a download takes: a 300 MB sample, and the database it keeps.
const DOWNLOAD_TAKES: u64 = 400 * 1024 * 1024;

/// Downloads the database, once the disk has room for it (`crate::room`).
fn install(handle: &Entity<PuzzleDb>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let handle = handle.downgrade();
    move |_, window, cx| {
        let handle = handle.clone();
        crate::room::with_room(
            Some(DOWNLOAD_TAKES),
            "Download anyway",
            window,
            cx,
            move |_, cx| {
                handle.update(cx, |db, cx| db.install(cx)).ok();
            },
        );
    }
}

/// The puzzles as Settings → Storage lists them with every other download: what is kept, or
/// the download's progress, with Download, Cancel or Update and Delete.
pub fn row(cx: &App) -> widgets::DownloadRow {
    let handle = cx.global::<PuzzleDbHandle>().0.clone();
    let this = handle.read(cx);
    let act = |run| act(&handle, run);
    let row = |detail: String| {
        widgets::DownloadRow::new("storage-puzzles", icon("puzzle"), "Puzzles", detail)
            .error("storage-puzzles-error", this.shown_error(cx))
    };
    if this.busy(cx) {
        let (share, text) = this.progress_line();
        return row(text).progress(share).action(
            Button::new("db-cancel")
                .ghost()
                .small()
                .icon(icon("x"))
                .label("Cancel")
                .on_click(act(|db, _, cx| db.cancel(cx))),
        );
    }
    if this.status(cx).installed {
        return row(this.installed_line(cx))
            .action(
                Button::new("db-refresh")
                    .ghost()
                    .small()
                    .icon(icon("refresh-cw"))
                    .label("Update")
                    .tooltip("Download a fresh sample (~300 MB)")
                    .on_click(install(&handle)),
            )
            .action(
                Button::new("db-delete")
                    .ghost()
                    .small()
                    .icon(icon("trash-2"))
                    .accessibility_label("Delete the puzzles")
                    .on_click(act(|db, window, cx| db.ask_delete(window, cx))),
            );
    }
    row("About 300 MB · for offline puzzles, Storm, Streak and Rush".into()).action(
        Button::new("db-install")
            .outline()
            .small()
            .icon(icon("download"))
            .label("Download")
            .on_click(install(&handle)),
    )
}

/// A press that runs `run` on the puzzle database.
fn act(
    handle: &Entity<PuzzleDb>,
    run: fn(&mut PuzzleDb, &mut Window, &mut Context<PuzzleDb>),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
    let handle = handle.downgrade();
    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        handle.update(cx, |db, cx| run(db, window, cx)).ok();
    }
}

/// The installed database: what it holds (`line`), a fresh sample and Delete.
fn installed(handle: &Entity<PuzzleDb>, line: String, palette: &Palette) -> AnyElement {
    v_flex()
        .gap(space::S)
        .child(
            h_flex()
                .gap(space::S)
                .text_size(font::LARGE)
                .child(
                    icon("circle-check")
                        .size(icon_size::MEDIUM)
                        .text_color(palette.success),
                )
                .child(line),
        )
        .child(
            h_flex()
                .gap(space::S)
                .flex_wrap()
                .child(
                    Button::new("db-refresh")
                        .outline()
                        .small()
                        .icon(icon("refresh-cw"))
                        .label("Download a fresh sample (~300 MB)")
                        .on_click(install(handle)),
                )
                .child(
                    Button::new("db-delete")
                        .danger()
                        .small()
                        .icon(icon("trash-2"))
                        .label("Delete")
                        .on_click(act(handle, |db, window, cx| db.ask_delete(window, cx))),
                ),
        )
        .into_any_element()
}

/// Download, see and delete the puzzles Downloaded mode plays from; `compact`
/// leaves out its title and frame, for a page that names it already.
pub fn card(compact: bool, cx: &App, palette: &Palette) -> impl IntoElement + use<> {
    let handle = cx.global::<PuzzleDbHandle>().0.clone();
    let this = handle.read(cx);
    let act = |run| act(&handle, run);
    let hint = |text: String| widgets::caption(text, palette);
    let body: AnyElement = if this.busy(cx) {
        let (share, text) = this.progress_line();
        v_flex()
            .gap(space::S)
            .child(widgets::progress_bar("puzzle-db-progress", share, palette))
            .child(hint(text))
            .child(
                h_flex().child(
                    Button::new("db-cancel")
                        .outline()
                        .small()
                        .icon(icon("x"))
                        .label("Cancel")
                        .on_click(act(|db, _, cx| db.cancel(cx))),
                ),
            )
            .into_any_element()
    } else if this.status(cx).installed {
        installed(&handle, this.installed_line(cx), palette)
    } else {
        v_flex()
            .gap(space::S)
            .child(hint("About 300 MB download · keeps 100,000 puzzles".into()))
            .child(
                h_flex().child(
                    Button::new("db-install")
                        .primary()
                        .icon(icon("download"))
                        .label("Download puzzle database")
                        .on_click(install(&handle)),
                ),
            )
            .into_any_element()
    };
    v_flex()
        .w_full()
        .max_w(px(440.))
        .gap(space::XS)
        .when(!compact, |card| {
            card.p(space::L)
                .border_1()
                .border_color(palette.border)
                .rounded(radii::BOX)
                .bg(palette.bg)
                .child(
                    div()
                        .text_size(font::LARGE)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.highlighted)
                        .child("Puzzle database"),
                )
                .child(hint("For offline puzzles, Storm, Streak and Rush".into()))
        })
        .child(div().when(!compact, |body| body.mt(space::S)).child(body))
        .children(this.shown_error(cx).map(|error| {
            div()
                .text_size(font::SMALL)
                .text_color(palette.error)
                .child(error)
        }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use super::PuzzleDbHandle;
    use crate::test_app::Started;

    /// A failed status read left its error under the page after a later read worked.
    #[gpui_kit::test]
    fn a_status_read_that_works_clears_an_earlier_failure(cx: &mut gpui_kit::TestAppContext) {
        let mut app = Started::new(cx);
        let db = app.with_window(|_, cx| {
            super::init(cx);
            cx.global::<PuzzleDbHandle>().0.clone()
        });
        app.with_window(|_, cx| {
            db.update(cx, |db, cx| {
                db.error = Some("The puzzle database could not be read".into());
                db.refresh(cx);
            })
        });
        app.wait_for("the status read to clear the failure", |_, cx| {
            db.read(cx).error.is_none()
        });
    }

    /// Cancel stops a download under way: the install ends at once, with nothing installed.
    #[gpui_kit::test]
    fn cancel_stops_the_download_under_way(cx: &mut gpui_kit::TestAppContext) {
        let asked = Arc::new(AtomicBool::new(false));
        let server = {
            let asked = Arc::clone(&asked);
            // The database's first bytes never come, as from a stalled connection.
            kchess_testkit::Server::start(move |request, out| {
                if !request.target.starts_with("/database/") {
                    return kchess_testkit::respond(out, 404, "text/plain", b"");
                }
                asked.store(true, Ordering::SeqCst);
                kchess_testkit::ndjson_stream(out, Vec::new(), Duration::MAX, || true, |_| None)
            })
            .expect("a stand-in Lichess")
        };
        let mut app = Started::with_lichess(cx, Some(server.base().to_string()));
        let db = app.with_window(|_, cx| {
            super::init(cx);
            cx.global::<PuzzleDbHandle>().0.clone()
        });
        app.with_window(|_, cx| db.update(cx, |db, cx| db.install(cx)));
        app.wait_for("the download to start", |_, _| asked.load(Ordering::SeqCst));
        app.with_window(|_, cx| db.update(cx, |db, cx| db.cancel(cx)));
        app.wait_for("the install to end", |_, cx| db.read(cx).progress.is_none());
        assert!(app.with_window(|_, cx| db.read(cx).error.is_none()));
    }

    /// The download's end and the install's answer come on their own channels, in either order:
    /// an end heard after the answer put back the progress the answer had cleared, and the
    /// install never ended (Linux CI, run 45784716724).
    #[gpui_kit::test]
    fn an_end_heard_after_the_installs_answer_leaves_it_ended(cx: &mut gpui_kit::TestAppContext) {
        use crate::core::{AppCore, ClientEvent, CoreEvent};
        use kchess_contracts::types::{PuzzleDbPhase, PuzzleDbProgress};
        let asked = Arc::new(AtomicBool::new(false));
        let server = {
            let asked = Arc::clone(&asked);
            kchess_testkit::Server::start(move |request, out| {
                if !request.target.starts_with("/database/") {
                    return kchess_testkit::respond(out, 404, "text/plain", b"");
                }
                asked.store(true, Ordering::SeqCst);
                kchess_testkit::ndjson_stream(out, Vec::new(), Duration::MAX, || true, |_| None)
            })
            .expect("a stand-in Lichess")
        };
        let mut app = Started::with_lichess(cx, Some(server.base().to_string()));
        let db = app.with_window(|_, cx| {
            super::init(cx);
            cx.global::<PuzzleDbHandle>().0.clone()
        });
        app.with_window(|_, cx| db.update(cx, |db, cx| db.install(cx)));
        app.wait_for("the download to start", |_, _| asked.load(Ordering::SeqCst));
        app.with_window(|_, cx| db.update(cx, |db, cx| db.cancel(cx)));
        app.wait_for("the download to stop", |_, cx| !db.read(cx).busy(cx));
        app.wait_for("the install's answer", |_, cx| {
            cx.global::<AppCore>().bridge.waiting() == 0
        });
        // The end again, as when it is heard after the answer.
        app.with_window(|_, cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| {
                cx.emit(ClientEvent::Event(CoreEvent::PuzzleDbProgress(
                    PuzzleDbProgress {
                        phase: PuzzleDbPhase::Cancelled,
                        received: 0,
                        kept: 0,
                        total: None,
                        message: None,
                    },
                )));
            });
        });
        app.cx().run_until_parked();
        assert!(app.with_window(|_, cx| db.read(cx).progress.is_none()));
    }

    /// A failure shown stays shown when the status is read again: only the next download or
    /// delete, or the page shown again, clears it. (A status read answered after the failure
    /// once cleared it.)
    #[gpui_kit::test]
    fn a_status_read_leaves_a_failure_shown(cx: &mut gpui_kit::TestAppContext) {
        let server = kchess_testkit::Server::start(|_, out| {
            kchess_testkit::respond(out, 404, "text/plain", b"")
        })
        .expect("a stand-in Lichess");
        let mut app = Started::with_lichess(cx, Some(server.base().to_string()));
        let db = app.with_window(|_, cx| {
            super::init(cx);
            cx.global::<PuzzleDbHandle>().0.clone()
        });
        app.with_window(|_, cx| {
            db.update(cx, |db, cx| {
                db.failed(&kchess_contracts::CoreError::new("no"));
                db.status.update(cx, |status, cx| status.refresh(cx));
            })
        });
        app.wait_for("the read answered", |_, cx| {
            let status = db.read(cx).status.read(cx);
            !status.busy() && status.value().is_some()
        });
        assert!(app.with_window(|_, cx| db.read(cx).shown_error(cx).is_some()));
        app.with_window(|_, cx| db.update(cx, |db, cx| db.install(cx)));
        // The install clears the failure shown as it starts: either answer ends it, a refusal
        // keeping its progress on the card.
        app.wait_for("the install's answer", |_, cx| {
            let db = db.read(cx);
            db.progress.is_none() || db.error.is_some()
        });
    }

    /// Deleting while a download runs is refused by the core: the refusal is logged and stays
    /// shown, whenever the status read asked before it lands.
    #[gpui_kit::test]
    fn deleting_during_a_download_shows_and_logs_the_refusal(cx: &mut gpui_kit::TestAppContext) {
        let asked = Arc::new(AtomicBool::new(false));
        let server = {
            let asked = Arc::clone(&asked);
            kchess_testkit::Server::start(move |request, out| {
                if !request.target.starts_with("/database/") {
                    return kchess_testkit::respond(out, 404, "text/plain", b"");
                }
                asked.store(true, Ordering::SeqCst);
                kchess_testkit::ndjson_stream(out, Vec::new(), Duration::MAX, || true, |_| None)
            })
            .expect("a stand-in Lichess")
        };
        let mut app = Started::with_lichess(cx, Some(server.base().to_string()));
        let db = app.with_window(|_, cx| {
            super::init(cx);
            cx.global::<PuzzleDbHandle>().0.clone()
        });
        app.with_window(|_, cx| db.update(cx, |db, cx| db.install(cx)));
        app.wait_for("the download to start", |_, _| asked.load(Ordering::SeqCst));
        let before = kchess_ui_app::tests::logged_in("puzzle-db");
        app.with_window(|_, cx| db.update(cx, |db, cx| db.delete(cx)));
        app.wait_for("the refusal logged", |_, _| {
            kchess_ui_app::tests::logged_in("puzzle-db") > before
        });
        // The database's first status read, asked before the delete, may land after it: it once
        // cleared the refusal shown (3 runs in 15).
        app.wait_for("the refusal shown", |_, cx| db.read(cx).error.is_some());
        for _ in 0..20 {
            app.cx().run_until_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            app.with_window(|_, cx| db.read(cx).error.is_some()),
            "still shown"
        );
        app.with_window(|_, cx| db.update(cx, |db, cx| db.cancel(cx)));
    }
}
