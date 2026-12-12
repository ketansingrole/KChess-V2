//! The downloaded puzzle database: its state as the core reports it
//! (`puzzleDbStatus`, `puzzledb:progress`), downloading, cancelling and deleting it, and the card
//! that shows it on Puzzles, and its row in Settings → Storage.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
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
    error: Option<kchess_contracts::said::Said>,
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
        self.error = Some(crate::loading::failed("puzzle-db", cause));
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
            text::data::DELETE_THE_PUZZLE_DATABASE,
            text::data::THIS_REMOVES_THE_PUZZLES_STORED_ON,
            text::data::DELETE,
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
            .as_ref()
            .map(|error| kchess_ui::text::said(error).into())
            .or_else(|| self.status.read(cx).error())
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
            PuzzleDbPhase::Importing => text::data::SAVING_PUZZLES.to_string(),
            PuzzleDbPhase::Failed => progress.message.map_or_else(
                || text::data::THE_DOWNLOAD_FAILED.to_string(),
                |said| text::said(&said),
            ),
            PuzzleDbPhase::Downloading | PuzzleDbPhase::Done | PuzzleDbPhase::Cancelled => {
                match total {
                    Some(total) => text::data::downloading_bytes_of(
                        format_bytes(received),
                        format_bytes(total),
                    ),
                    None => text::data::downloading_bytes(format_bytes(received)),
                }
            }
        };
        let kept = progress.kept as f64;
        let share = total
            .filter(|total| *total > 0.)
            .map(|total| (received / total).min(1.) as f32);
        let text = if kept > 0. {
            text::data::picked_so_far(&text, text::puzzles_count(text::Count::of(kept)))
        } else {
            text
        };
        (share, text)
    }

    /// "100,000 puzzles · 96 MB on disk · downloaded 11/2/2026".
    fn installed_line(&self, cx: &App) -> String {
        let status = self.status(cx);
        let mut line = text::data::on_disk(
            text::puzzles_count(text::Count::of(status.count as f64)),
            format_bytes(status.bytes as f64),
        );
        if let Some(at) = status.imported_at {
            let day = crate::dates::local_format(at as f64, kchess_ui::locale::Form::NumericDate);
            line.push_str(&text::data::downloaded(&day));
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
            text::data::DOWNLOAD_ANYWAY.as_str(),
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
        widgets::DownloadRow::new(
            "storage-puzzles",
            icon("puzzle"),
            text::PAGE_PUZZLES,
            detail,
        )
        .error("storage-puzzles-error", this.shown_error(cx))
    };
    if this.busy(cx) {
        let (share, text) = this.progress_line();
        return row(text).progress(share).action(
            Button::new("db-cancel")
                .ghost()
                .small()
                .icon(icon("x"))
                .label(text::CANCEL)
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
                    .label(text::data::UPDATE)
                    .tooltip(text::data::DOWNLOAD_A_FRESH_SAMPLE_300_MB)
                    .on_click(install(&handle)),
            )
            .action(
                Button::new("db-delete")
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("trash-2"))
                    .accessibility_label(text::data::DELETE_THE_PUZZLES)
                    .on_click(act(|db, window, cx| db.ask_delete(window, cx))),
            );
    }
    row(text::data::ABOUT_300_MB_FOR_OFFLINE_PUZZLES.into()).action(
        Button::new("db-install")
            .outline()
            .small()
            .icon(icon("download"))
            .label(text::data::DOWNLOAD)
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
                        .label(text::data::DOWNLOAD_A_FRESH_SAMPLE_300_MB)
                        .on_click(install(handle)),
                )
                .child(
                    Button::new("db-delete")
                        .danger()
                        .small()
                        .icon(icon("trash-2"))
                        .label(text::data::DELETE)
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
                        .label(text::CANCEL)
                        .on_click(act(|db, _, cx| db.cancel(cx))),
                ),
            )
            .into_any_element()
    } else if this.status(cx).installed {
        installed(&handle, this.installed_line(cx), palette)
    } else {
        v_flex()
            .gap(space::S)
            .child(hint(text::data::ABOUT_300_MB_DOWNLOAD_KEEPS_100.into()))
            .child(
                h_flex().child(
                    Button::new("db-install")
                        .primary()
                        .icon(icon("download"))
                        .label(text::data::DOWNLOAD_PUZZLE_DATABASE)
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
                        .text_label()
                        .text_color(palette.highlighted)
                        .child(text::data::PUZZLE_DATABASE),
                )
                .child(hint(
                    text::data::FOR_OFFLINE_PUZZLES_STORM_STREAK_AND.into(),
                ))
        })
        .child(div().when(!compact, |body| body.mt(space::S)).child(body))
        .children(this.shown_error(cx).map(|error| {
            div()
                .text_size(font::SMALL)
                .text_color(palette.error)
                .child(error)
        }))
}
