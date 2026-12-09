//! Studies → Lichess: the studies on a connected
//! account, opened (kept offline first) or kept offline to open later, and the analysis board sent
//! to one of them or to a new private study.

use kchess_contracts::calls;
use kchess_contracts::check::{ChapterName, LichessId, PgnText, StudyId, Username};
use kchess_contracts::types::{LichessStudy, RemoteStudy, Reply, Study, StudyCommand};
use kchess_ui::space;
use kchess_ui::theme::font;
use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{CARD_GAP, CARD_MIN, StudiesPage, summary};
use crate::core::AppCore;
use crate::studies::StudyHandle;
use crate::theme::Palette;
use crate::widgets::time_ago;
use crate::widgets::{self, Choice};
use kchess_games::now_ms;
use kchess_ui::icon;
use kchess_ui_app::loading::Loading;

/// A list fetched this recently is shown without asking again; a failure waits this long.
const FRESH_FOR: f64 = 5. * 60_000.;
const RETRY_AFTER: f64 = 60_000.;
const NEW_STUDY: &str = "new-study";

/// One account's list (`Entry`).
#[derive(Default)]
pub(crate) struct Entry {
    items: Option<Vec<LichessStudy>>,
    fetched_at: f64,
    attempted_at: f64,
    /// Its load: whether it waits, what failed, and whether the account must connect again.
    loading: Loading,
}

/// The Lichess tab's state on the Studies page.
pub(crate) struct LichessTab {
    pub(crate) account: String,
    pub(crate) entries: HashMap<String, Entry>,
    pub(crate) busy: bool,
    message: String,
    target: Entity<SelectState<Vec<Choice>>>,
    account_select: Entity<SelectState<Vec<Choice>>>,
}

pub(crate) fn new_tab(
    window: &mut Window,
    cx: &mut Context<StudiesPage>,
) -> (LichessTab, Vec<Subscription>) {
    let target = cx.new(|cx| {
        SelectState::new(
            vec![Choice::new(NEW_STUDY, "A new private study")],
            None,
            window,
            cx,
        )
    });
    target.update(cx, |state, cx| {
        state.set_selected_value(&SharedString::from(NEW_STUDY), window, cx)
    });
    let account_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
    let subscriptions = vec![cx.subscribe_in(
        &account_select,
        window,
        |this, _, event: &SelectEvent<Vec<Choice>>, window, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                this.lichess.account = value.to_string();
                this.lichess.message.clear();
                this.sync_targets(window, cx);
                this.load_lichess(false, window, cx);
            }
        },
    )];
    (
        LichessTab {
            account: String::new(),
            entries: HashMap::new(),
            busy: false,
            message: String::new(),
            target,
            account_select,
        },
        subscriptions,
    )
}

impl StudiesPage {
    fn entry(&self) -> Option<&Entry> {
        self.lichess
            .entries
            .get(&self.lichess.account.to_lowercase())
    }

    /// The account's studies, unless fetched (or failed) a moment ago.
    pub(super) fn load_lichess(
        &mut self,
        force: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let account = self.lichess.account.clone();
        if account.is_empty() {
            return;
        }
        let key = account.to_lowercase();
        let entry = self.lichess.entries.entry(key.clone()).or_default();
        let at = now_ms() as f64;
        if entry.loading.busy()
            || (!force
                && (entry.loading.needs_reconnect()
                    || (entry.items.is_some() && at - entry.fetched_at < FRESH_FOR)
                    || (entry.attempted_at > 0. && at - entry.attempted_at < RETRY_AFTER)))
        {
            return;
        }
        let turn = entry.loading.start();
        entry.attempted_at = at;
        cx.notify();
        let studies = cx.global::<AppCore>().lookup(calls::LichessStudies {
            account: Username(account),
        });
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = studies.await;
            this.update_in(cx, |this, window, cx| {
                let Some(entry) = this.lichess.entries.get_mut(&key) else {
                    return;
                };
                if !entry.loading.settle_reply(turn, "studies", &result) {
                    return;
                }
                // Asked to reconnect, or failed: its `loading` says so.
                if let Ok(Reply::Done(studies)) = result {
                    entry.items = Some(studies);
                    entry.fetched_at = now_ms() as f64;
                }
                this.sync_targets(window, cx);
                cx.notify();
            })
            .ok();
        });
        entry.loading.hold(task);
    }

    /// The account the tab shows follows the one playing online. Done as the accounts change,
    /// never while drawing: each Select told its items asks for its page to be drawn again.
    pub(super) fn sync_lichess_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let accounts = crate::accounts::handle(cx);
        let (connected, active) = {
            let accounts = accounts.read(cx);
            (accounts.connected(), accounts.active(cx))
        };
        let keep = connected
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&self.lichess.account));
        if !keep {
            self.lichess.account = active.unwrap_or_default();
        }
        crate::accounts::fill_account_select(
            &self.lichess.account_select,
            crate::accounts::account_choices(&connected),
            &self.lichess.account,
            window,
            cx,
        );
        // Accounts that are gone take their lists with them.
        let kept: Vec<String> = connected.iter().map(|name| name.to_lowercase()).collect();
        self.lichess.entries.retain(|key, _| kept.contains(key));
        self.sync_targets(window, cx);
        if crate::prefs::get(cx).studies_tab.as_deref() == Some("lichess") {
            self.load_lichess(false, window, cx);
        }
    }

    /// Where Send can go: a new study, or one of the account's studies, once they have come.
    fn sync_targets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut targets = vec![Choice::new(NEW_STUDY, "A new private study")];
        if let Some(items) = self.entry().and_then(|entry| entry.items.clone()) {
            targets.extend(
                items
                    .iter()
                    .map(|study| Choice::new(study.id.clone(), study.name.clone())),
            );
        }
        self.lichess
            .target
            .update(cx, |state, cx| state.set_items(targets, window, cx));
    }

    /// The offline copy of a cloud study on this account.
    fn offline_copy(&self, id: &str, cx: &App) -> Option<Study> {
        let account = self.lichess.account.to_lowercase();
        cx.global::<StudyHandle>()
            .0
            .read(cx)
            .items()
            .iter()
            .find(|study| {
                study
                    .cloud
                    .as_ref()
                    .is_some_and(|cloud| cloud.id == id && cloud.account.to_lowercase() == account)
            })
            .cloned()
    }

    /// Keep a cloud study on this computer (`library.offline`); its id in the library, and whether
    /// offline edits were kept apart from the cloud version.
    fn keep_offline(
        account: String,
        item: LichessStudy,
        window: &mut Window,
        cx: &mut App,
        then: impl FnOnce(String, bool, &mut Window, &mut App) + 'static,
        fail: impl FnOnce(String, &mut Window, &mut App) + 'static,
    ) {
        let id = item.id.clone();
        let chapters = cx.global::<AppCore>().request(calls::LichessStudyChapters {
            account: Username(account.clone()),
            id: LichessId(id.clone()),
        });
        let library = cx.global::<StudyHandle>().0.clone();
        window
            .spawn(cx, async move |cx| {
                let download = match chapters.await {
                    Ok(Reply::NeedsReconnect) => {
                        cx.update(|window, cx| {
                            fail(String::new(), window, cx);
                            ask_study_permission(&account, window, cx)
                        })
                        .ok();
                        return;
                    }
                    Ok(Reply::Done(download)) => download,
                    Err(cause) => {
                        let message = kchess_ui_app::loading::failure("studies", &cause);
                        cx.update(|window, cx| fail(message, window, cx)).ok();
                        return;
                    }
                };
                // A chapter in a variant KChess does not play cannot be replayed.
                if download
                    .chapters
                    .iter()
                    .any(|chapter| !crate::game::pgn_analysable(&chapter.pgn))
                {
                    let note = super::VARIANT_IMPORT.to_string();
                    cx.update(|window, cx| fail(note, window, cx)).ok();
                    return;
                }
                let command = StudyCommand::Offline {
                    account,
                    remote: RemoteStudy {
                        id,
                        name: item.name,
                    },
                    chapters: download.chapters,
                    modified: download.modified,
                };
                let answer = cx.update(|_, cx| library.read(cx).command(command));
                let Ok(answer) = answer else { return };
                let result = answer.await;
                cx.update(|window, cx| match result {
                    Ok(result) => {
                        library.update(cx, |library, cx| {
                            library.apply(&result);
                            cx.notify();
                        });
                        match result.id {
                            Some(saved) => then(saved, result.conflict == Some(true), window, cx),
                            None => fail("The study could not be saved offline".into(), window, cx),
                        }
                    }
                    Err(cause) => fail(cause, window, cx),
                })
                .ok();
            })
            .detach();
    }

    /// Open the offline copy, or keep the study offline first.
    fn open_remote(&mut self, item: LichessStudy, window: &mut Window, cx: &mut Context<Self>) {
        let id = item.id.clone();
        if let Some(saved) = self.offline_copy(&id, cx) {
            Self::open(saved.id, window, cx);
            return;
        }
        self.lichess.busy = true;
        self.lichess.message.clear();
        cx.notify();
        let page = cx.entity().downgrade();
        let failed = page.clone();
        Self::keep_offline(
            self.lichess.account.clone(),
            item,
            window,
            cx,
            move |saved, _, window, cx| {
                page.update(cx, |page, cx| {
                    page.lichess.busy = false;
                    cx.notify();
                })
                .ok();
                Self::open(saved, window, cx);
            },
            move |note, _, cx| {
                failed
                    .update(cx, |page, cx| {
                        page.lichess.busy = false;
                        page.lichess.message = note;
                        cx.notify();
                    })
                    .ok();
            },
        );
    }

    /// `download`: keep (or refresh) the offline copy; the study on the board takes it in. An
    /// offline copy Lichess has not changed since is not downloaded again: Lichess is asked when
    /// the study last changed, without sending it, and its answer is compared with the time
    /// Lichess gave the copy when it was downloaded, never with this computer's clock. A copy
    /// Lichess gave no time (an upload, an older copy) is downloaded.
    fn download(&mut self, item: LichessStudy, window: &mut Window, cx: &mut Context<Self>) {
        self.lichess.busy = true;
        self.lichess.message.clear();
        cx.notify();
        // The account asked for it is used throughout: switched meanwhile, the download once
        // went on with the other account's login.
        let account = self.lichess.account.clone();
        let kept_modified = self
            .offline_copy(&item.id, cx)
            .and_then(|copy| copy.cloud)
            .and_then(|cloud| cloud.lichess_modified);
        let Some(kept_modified) = kept_modified else {
            self.fetch(item, account, window, cx);
            return;
        };
        let modified = cx.global::<AppCore>().request(calls::LichessStudyModified {
            account: Username(account.clone()),
            id: LichessId(item.id.clone()),
        });
        // gpui-lints: allow(unguarded_answer) one download at a time: `busy` hides the button until it ends
        cx.spawn_in(window, async move |this, cx| {
            let modified = modified.await;
            this.update_in(cx, |this, window, cx| match modified {
                Ok(Reply::Done(Some(modified))) if modified <= kept_modified => {
                    this.lichess.busy = false;
                    this.lichess.message = "Already up to date".into();
                    cx.notify();
                }
                // Lichess did not say, or asking failed: the download says what is wrong.
                _ => this.fetch(item, account, window, cx),
            })
            .ok();
        })
        .detach();
    }

    /// Downloads the study whole and keeps it offline.
    fn fetch(
        &mut self,
        item: LichessStudy,
        account: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The board's own edits reach the library before the cloud copy is merged in.
        let flushed = kchess_ui_board::analysis::save_study(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(flushed) = flushed {
                let _ = flushed.await;
            }
            this.update_in(cx, |this, window, cx| {
                this.merge_cloud(item, account, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Keep the cloud copy, then reopen it on the board when the board shows that study.
    fn merge_cloud(
        &mut self,
        item: LichessStudy,
        account: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = cx.entity().downgrade();
        let failed = page.clone();
        Self::keep_offline(
            account,
            item,
            window,
            cx,
            move |saved, conflict, window, cx| {
                kchess_ui_board::analysis::open(
                    kchess_ui_board::analysis::Open::StudyChanged(saved),
                    window,
                    cx,
                );
                page.update(cx, |page, cx| {
                    page.lichess.busy = false;
                    page.lichess.message = if conflict {
                        "Your offline edits were kept. The cloud version was downloaded as a separate copy.".into()
                    } else {
                        "Study available offline".into()
                    };
                    cx.notify();
                })
.ok();
            },
            move |note, _, cx| {
                failed
                    .update(cx, |page, cx| {
                        page.lichess.busy = false;
                        page.lichess.message = note;
                        cx.notify();
                    })
                    .ok();
            },
        );
    }

    /// Every study of the account's kept offline, downloaded in one request. A study in a
    /// variant KChess does not play is left out and counted.
    fn download_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let account = self.lichess.account.clone();
        if account.is_empty() || self.lichess.busy {
            return;
        }
        self.lichess.busy = true;
        self.lichess.message.clear();
        cx.notify();
        let export = cx.global::<AppCore>().request(calls::LichessStudiesExport {
            account: Username(account.clone()),
        });
        let library = cx.global::<StudyHandle>().0.clone();
        cx.spawn_in(window, async move |this, cx| {
            let note = match export.await {
                Ok(Reply::NeedsReconnect) => {
                    cx.update(|window, cx| ask_study_permission(&account, window, cx))
                        .ok();
                    String::new()
                }
                Err(cause) => kchess_ui_app::loading::failure("studies", &cause),
                Ok(Reply::Done(studies)) => {
                    let (mut kept, mut skipped) = (0, 0);
                    let mut failure = None;
                    for study in studies {
                        if study
                            .chapters
                            .iter()
                            .any(|chapter| !crate::game::pgn_analysable(&chapter.pgn))
                        {
                            skipped += 1;
                            continue;
                        }
                        let command = StudyCommand::Offline {
                            account: account.clone(),
                            remote: RemoteStudy {
                                id: study.id,
                                name: study.name,
                            },
                            chapters: study.chapters,
                            modified: study.modified,
                        };
                        let Ok(answer) = cx.update(|_, cx| library.read(cx).command(command))
                        else {
                            return;
                        };
                        match answer.await {
                            Ok(result) => {
                                cx.update(|_, cx| {
                                    library.update(cx, |library, cx| {
                                        library.apply(&result);
                                        cx.notify();
                                    })
                                })
                                .ok();
                                kept += 1;
                            }
                            // The library is full: the rest would fail the same way.
                            Err(cause) => {
                                failure = Some(cause);
                                break;
                            }
                        }
                    }
                    downloaded_note(kept, skipped, failure)
                }
            };
            this.update(cx, |this, cx| {
                this.lichess.busy = false;
                this.lichess.message = note;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// `send`: the analysis board as a chapter of a study (or a new private one).
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = kchess_ui_board::analysis::shown(window, cx) else {
            return;
        };
        let (pgn, chapter_name) = {
            let study = cx
                .global::<StudyHandle>()
                .0
                .read(cx)
                .study(&board.study_id)
                .map(|study| study.name.clone());
            let name = study
                .or_else(|| Some(board.event).filter(|event| !event.is_empty()))
                .unwrap_or_else(|| "KChess analysis".into());
            (board.pgn, name.chars().take(100).collect::<String>())
        };
        let account = self.lichess.account.clone();
        let target = self
            .lichess
            .target
            .read(cx)
            .selected_value()
            .map(|value| value.to_string())
            .filter(|value| value != NEW_STUDY)
            .unwrap_or_default();
        self.lichess.busy = true;
        self.lichess.message.clear();
        cx.notify();
        let sent = cx.global::<AppCore>().request(calls::ExportToLichessStudy {
            account: Username(account.clone()),
            study_id: StudyId(target.clone()),
            name: ChapterName(chapter_name.clone()),
            pgn: PgnText(pgn),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = sent.await;
            this.update_in(cx, |this, window, cx| {
                this.lichess.busy = false;
                match result {
                    Ok(Reply::NeedsReconnect) => ask_study_permission(&account, window, cx),
                    Ok(Reply::Done(_)) => {
                        this.lichess.message = if target.is_empty() {
                            format!("Created a private study with “{chapter_name}”")
                        } else {
                            format!("Added “{chapter_name}” as a chapter")
                        };
                        this.load_lichess(true, window, cx);
                    }
                    Err(cause) => kchess_ui_app::notifications::error(
                        Some("Could not send to Lichess"),
                        kchess_ui_app::loading::failure("studies", &cause),
                        window,
                        cx,
                    ),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Send the analysis board to a study: which, and Send.
    fn render_send(&self, busy: bool, cx: &Context<Self>, palette: &Palette) -> Div {
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .items_center()
            .child(
                div()
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child("Send the analysis board to"),
            )
            .child(
                div().min_w(px(200.)).child(
                    Select::new(&self.lichess.target)
                        .small()
                        .accessibility_label("Send the analysis board to"),
                ),
            )
            .child(
                Button::new("lichess-studies-send")
                    .primary()
                    .small()
                    .icon(icon("upload"))
                    // gpui-lints: allow(icon_per_label) uploads the study to Lichess, not a message
                    .label("Send")
                    .loading(busy)
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
            )
    }

    /// A Lichess study's card: its picture once kept offline, and a way to keep it or its latest.
    fn lichess_card(
        &mut self,
        item: &LichessStudy,
        busy: bool,
        card_width: Pixels,
        at: f64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = item.id.clone();
        let copy = self.offline_copy(&id, cx);
        let board = copy
            .as_ref()
            .and_then(|copy| summary(&copy.pgn).map(|summary| summary.fen))
            .map(|fen| self.preview(&fen, cx).into());
        let chapters = copy
            .as_ref()
            .map(|copy| copy.chapters.len())
            .filter(|count| *count > 0);
        let location = location(copy.is_some(), chapters);
        let page = cx.entity().downgrade();
        let (opened, downloaded) = (item.clone(), item.clone());
        widgets::StudyCard {
            id: format!("lichess-{id}"),
            name: item.name.clone(),
            picture: board.map(widgets::CardPicture::Board),
            location,
            description: None,
            edited: (item.updated_at > 0)
                .then(|| format!("Edited {}", time_ago(item.updated_at as f64, at))),
            rows: 3,
            menu: None,
            found: Vec::new(),
            action: Button::new(SharedString::from(format!("keep-{id}")))
                .outline()
                .small()
                .w_full()
                .icon(icon("download"))
                .label(if copy.is_some() {
                    "Download latest"
                } else {
                    "Make available offline"
                })
                .loading(busy)
                .disabled(busy)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.download(downloaded.clone(), window, cx)
                }))
                .into_any_element(),
            width: card_width,
            on_open: std::rc::Rc::new(move |window, cx| {
                page.update(cx, |page, cx| page.open_remote(opened.clone(), window, cx))
                    .ok();
            }),
        }
        .into_any_element()
    }

    pub(super) fn render_lichess(
        &mut self,
        width: Pixels,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let (error, needs_reconnect, loading, items) =
            self.entry().map_or((None, false, false, None), |entry| {
                (
                    entry.loading.error().cloned(),
                    entry.loading.needs_reconnect(),
                    entry.loading.busy(),
                    entry.items.clone(),
                )
            });
        let several = crate::accounts::handle(cx).read(cx).connected().len() > 1;
        let status = if !self.lichess.message.is_empty() {
            self.lichess.message.clone()
        } else if let Some(error) = error {
            error.to_string()
        } else if needs_reconnect {
            String::new()
        } else if items.as_ref().is_some_and(Vec::is_empty) {
            "No studies on this account yet".into()
        } else {
            String::new()
        };
        let busy = self.lichess.busy;
        // Sending goes in the toolbar, over the list: under it, the list pushed it down as it
        // loaded, under the pointer.
        let send = self.render_send(busy, cx, palette);
        let toolbar = h_flex()
            .flex_wrap()
            .gap(space::S)
            .when(several, |row| {
                row.child(
                    div().w(px(180.)).child(
                        Select::new(&self.lichess.account_select)
                            .small()
                            .accessibility_label("Account"),
                    ),
                )
            })
            .child(
                Button::new("lichess-studies-refresh")
                    .outline()
                    .small()
                    .icon(icon("refresh-cw"))
                    .label("Refresh")
                    .loading(loading)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.load_lichess(true, window, cx)),
                    ),
            )
            .child(
                Button::new("lichess-studies-download-all")
                    .outline()
                    .small()
                    .icon(icon("download"))
                    .label("Make all available offline")
                    .loading(busy)
                    .disabled(busy || items.as_ref().is_none_or(Vec::is_empty))
                    .on_click(cx.listener(|this, _, window, cx| this.download_all(window, cx))),
            )
            .child(div().flex_1())
            .child(send);
        let items = items.unwrap_or_default();
        let (count, card_width) = widgets::columns(width, CARD_MIN, CARD_GAP);
        let at = now_ms() as f64;
        let cards: Vec<AnyElement> = items
            .iter()
            .map(|item| self.lichess_card(item, busy, card_width, at, cx))
            .collect();
        let mut rows = Vec::new();
        let mut cards = cards.into_iter().peekable();
        while cards.peek().is_some() {
            rows.push(
                h_flex()
                    .gap(CARD_GAP)
                    .items_start()
                    .children(cards.by_ref().take(count)),
            );
        }
        v_flex()
            .gap(space::L)
            .child(toolbar)
            .when(needs_reconnect && status.is_empty(), |tab| {
                tab.child(studies_reconnect(&self.lichess.account))
            })
            // Named and announced: what a download or a send came to, or why it failed.
            .when(!status.is_empty(), |tab| {
                tab.child(
                    div()
                        .id("lichess-studies-status")
                        .test_support()
                        .aria_label(status.clone())
                        .relative()
                        .text_size(font::BODY)
                        .child(widgets::live_region(
                            "lichess-studies-status-spoken",
                            status.clone(),
                        ))
                        .child(status),
                )
            })
            .child(v_flex().gap(CARD_GAP).children(rows))
            .into_any_element()
    }
}

fn studies_reconnect(account: &str) -> widgets::StatusBanner {
    widgets::reconnect_banner(
        "lichess-studies-reconnect",
        format!("Connect @{account} again to let KChess read its studies."),
        false,
    )
}

fn ask_study_permission(account: &str, window: &mut Window, cx: &mut App) {
    widgets::ask_connect(
        window,
        cx,
        format!("Connect @{account} again"),
        "Lichess needs a new permission to share studies with KChess.",
        ("Reconnect", "Close"),
    );
}

/// What Download all says once it ends: the studies kept offline, those in variants KChess does
/// not play left out, and why it stopped early (`failure`).
fn downloaded_note(kept: usize, skipped: usize, failure: Option<impl std::fmt::Display>) -> String {
    let mut note = format!(
        "{} available offline",
        widgets::format_counted(kept as f64, "study", "studies")
    );
    if skipped > 0 {
        note.push_str(&format!(
            " · {skipped} in variants KChess does not play left out"
        ));
    }
    if let Some(cause) = failure {
        note = format!("{note} · {cause}");
    }
    note
}

/// Where a Lichess study is: on Lichess, and offline too when it is kept (`offline`) with its
/// `chapters`.
fn location(offline: bool, chapters: Option<usize>) -> String {
    format!(
        "{}{}",
        if offline {
            "Offline · Lichess"
        } else {
            "Lichess"
        },
        chapters
            .map(|count| format!(
                " · {}",
                widgets::format_counted(count as f64, "chapter", "chapters")
            ))
            .unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::{downloaded_note, location};

    #[test]
    fn download_all_counts_the_studies_kept_and_left_out() {
        let none: Option<&str> = None;
        assert_eq!(downloaded_note(1, 0, none), "1 study available offline");
        assert_eq!(
            downloaded_note(3, 2, none),
            "3 studies available offline · 2 in variants KChess does not play left out"
        );
        assert_eq!(
            downloaded_note(0, 0, Some("The library is full")),
            "0 studies available offline · The library is full"
        );
    }

    #[test]
    fn a_lichess_study_says_whether_it_is_kept_offline_and_its_chapters() {
        assert_eq!(location(false, None), "Lichess");
        assert_eq!(location(true, None), "Offline · Lichess");
        assert_eq!(location(true, Some(1)), "Offline · Lichess · 1 chapter");
        assert_eq!(location(true, Some(12)), "Offline · Lichess · 12 chapters");
    }
}
