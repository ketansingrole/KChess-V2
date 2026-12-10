//! The Studies page: the study library on this computer. Browse, search and open saved
//! studies on the analysis board, start or import one, and rename, copy, drill, upload or delete
//! them. Lichess's own studies are a tab of their own when an account is connected.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

// The app's services, the design system and the board, under the names this page's modules use.
// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

use kchess_ui::theme;
use kchess_ui_app::{accounts, core, log, prefs, studies, timer};
use kchess_ui_board::{board, export, game, widgets};

use kchess_contracts::calls;
use kchess_contracts::check::{ChapterName, LichessId, PgnText, StudyId, Username};
use kchess_contracts::types::{StudiesSort, StudiesTab, StudySyncRequest, StudySyncRequestFields};
use kchess_ui_nav::page::PageView;
use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, IndexPath, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::types::{ChapterInput, Study, StudyCommandFields, StudyCommandResult};
use kchess_domain::records::studies::StudySummary;
use kchess_ui::direction::h_flex;
use kchess_ui::notice::Notice;
use shakmaty::Color;

use crate::board::{BoardState, ChessBoard};
use crate::core::AppCore;
use crate::game::tree::TreeNode;
use crate::studies::{MAX_CHAPTERS, MAX_STUDIES, StudyHandle, StudyLibrary, document_pgn};
use crate::theme::Palette;
use crate::widgets::time_ago;
use kchess_games::now_ms;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{Measured, PAGE_BOTTOM, PAGE_TOP, side_padding};
mod grid;
mod import;
mod lichess;

#[doc(hidden)]
pub use grid::estimated_row;
use grid::*;
use import::*;

use crate::widgets::Pill;

const SORTS: [(StudiesSort, kchess_ui::text::Message); 2] = [
    (StudiesSort::Recent, text::studies::RECENTLY_EDITED),
    (StudiesSort::Name, text::NAME),
];
/// The cards' columns.
const CARD_MIN: Pixels = px(210.);
const CARD_GAP: Pixels = kchess_ui::space::CARD_GAP;
/// "Edited 2 min ago" is redrawn this often.
const CLOCK: Duration = Duration::from_secs(60);

/// What a study's card shows of it: its final position, players and event; none for a PGN that
/// cannot be imported.
/// A study's summary and what a search reads of it, with the PGN and name they were made from:
/// kept by the study's id, and made again once either changes. Looking one up hashes the id
/// alone, where keying them by PGN hashed every study's moves twice a frame.
struct Kept {
    pgn: String,
    name: String,
    summary: Option<StudySummary>,
    /// The name, players and event, lowercase.
    text: String,
}

fn summary(pgn: &str) -> Option<StudySummary> {
    kchess_domain::records::studies::summarize_study(pgn)
}

/// What a study is found by: its name, players and event, lowercase.
fn search_text(name: &str, summary: Option<&StudySummary>) -> String {
    format!(
        "{} {} {}",
        name,
        summary.map_or("", |summary| summary.players.as_str()),
        summary.map_or("", |summary| summary.event.as_str())
    )
    .to_lowercase()
}

/// Whether a study's search text holds every word searched for.
fn found_in(text: &str, words: &[&str]) -> bool {
    words.iter().all(|word| text.contains(word))
}

/// The studies by name (`by_name`), or the last changed first.
fn sort_studies(studies: &mut [&Study], by_name: bool) {
    if by_name {
        studies.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    } else {
        studies.sort_by(|a, b| b.updated_at_ms().total_cmp(&a.updated_at_ms()));
    }
}

/// Whether the Lichess tab is shown: when it was left there (`kept`), while an account is
/// connected; this device's studies otherwise.
fn on_lichess_tab(connected: bool, kept: Option<StudiesTab>) -> bool {
    connected && kept == Some(StudiesTab::Lichess)
}

/// Whether a Lichess study's offline copy can go up as a new study: only while its chapters
/// stand as downloaded.
fn uploadable_as_copy(study: &Study) -> bool {
    study
        .cloud
        .as_ref()
        .is_some_and(|cloud| !cloud.structure_changed)
}

/// What a study's menu calls removing it: a Lichess study's offline copy is only forgotten here.
fn remove_label(cloud: bool) -> &'static str {
    if cloud {
        text::studies::REMOVE_OFFLINE_COPY.as_str()
    } else {
        text::studies::DELETE.as_str()
    }
}

/// Alphabetical, with numbers read as numbers ("Study 2" before "Study 10"), ignoring case.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let number = |chars: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(digit) = chars.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(digit);
                        chars.next();
                    }
                    digits.trim_start_matches('0').to_string()
                };
                let (x, y) = (number(&mut a), number(&mut b));
                let order = x.len().cmp(&y.len()).then_with(|| x.cmp(&y));
                if order != std::cmp::Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order != std::cmp::Ordering::Equal {
                    return order;
                }
                a.next();
                b.next();
            }
        }
    }
}

pub struct StudiesPage {
    search: Entity<InputState>,
    sort: Entity<SelectState<Vec<SharedString>>>,
    /// The Lichess tab: the account's studies and what is being done with them.
    lichess: lichess::LichessTab,
    uploading: Option<String>,
    previews: crate::board::Previews,
    /// The page's scrolling, and where the cards' grid lies in it: only the rows of cards in view
    /// (and a margin around it) are made, laid out and drawn. Fifty cards, the library's limit,
    /// were most of opening the page.
    scroll: ScrollHandle,
    grid: Measured,
    /// Each row of cards' height as it was last laid out, and the cards' width then; a row not yet
    /// made is taken to be as tall as the first measured.
    row_heights: std::rc::Rc<std::cell::RefCell<RowHeights>>,
    /// Each listed study's summary and search text by its id: reading a summary parses the study
    /// and plays it out, and every frame of the page asks for each study's twice and searches it.
    summaries: std::cell::RefCell<HashMap<String, Kept>>,
    #[cfg(any(test, feature = "test-support"))]
    summaries_made: std::cell::Cell<usize>,
    area: Measured,
    focus: FocusHandle,
    _clock: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for StudiesPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl StudiesPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> StudiesPage {
        crate::prefs::observe(cx, |prefs| (prefs.studies_tab, prefs.studies_sort));
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::studies::SEARCH_BY_NAME_PLAYERS_OR_EVENT,
                window,
                cx,
            )
        });
        let sort_key = crate::prefs::get(cx)
            .studies_sort
            .unwrap_or(StudiesSort::Recent);
        let sort = cx.new(|cx| {
            kchess_ui::relabel::select(
                |_| {
                    SORTS
                        .iter()
                        .map(|(_, label)| SharedString::from(*label))
                        .collect()
                },
                Some(IndexPath::new(
                    SORTS
                        .iter()
                        .position(|(sort, _)| *sort == sort_key)
                        .unwrap_or(0),
                )),
                window,
                cx,
            )
        });
        let library = cx.global::<StudyHandle>().0.clone();
        let (lichess, lichess_subscriptions) = lichess::new_tab(window, cx);
        kchess_ui::relabel::on_change(window, cx, Self::sync_targets);
        let mut subscriptions = vec![
            cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.let_go(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&sort, |_, state, _: &SelectEvent<Vec<SharedString>>, cx| {
                let row = state
                    .read(cx)
                    .selected_index(cx)
                    .map_or(0, |index| index.row);
                crate::prefs::set(
                    cx,
                    crate::prefs::ViewPreference::StudiesSort(Some(SORTS[row.min(1)].0)),
                );
                cx.notify();
            }),
            cx.observe(&library, |this, _, cx| {
                this.let_go(cx);
                cx.notify();
            }),
            cx.observe_in(
                &crate::accounts::handle(cx),
                window,
                |this, _, window, cx| {
                    this.sync_lichess_account(window, cx);
                    cx.notify();
                },
            ),
        ];
        subscriptions.extend(lichess_subscriptions);
        let clock = crate::timer::redraw_every(CLOCK, cx);
        let mut page = StudiesPage {
            search,
            sort,
            lichess,
            uploading: None,
            previews: Default::default(),
            scroll: ScrollHandle::new(),
            grid: Measured::default(),
            row_heights: Default::default(),
            summaries: Default::default(),
            #[cfg(any(test, feature = "test-support"))]
            summaries_made: Default::default(),
            area: Measured::default(),
            focus: cx.focus_handle(),
            _clock: clock,
            _subscriptions: subscriptions,
        };
        page.sync_lichess_account(window, cx);
        page
    }

    /// The page was opened: the Lichess tab's list, when it is the one shown.
    pub(crate) fn shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::prefs::get(cx).studies_tab == Some(StudiesTab::Lichess) {
            self.load_lichess(false, window, cx);
        }
    }

    fn library(cx: &App) -> Entity<StudyLibrary> {
        cx.global::<StudyHandle>().0.clone()
    }

    /// Show the Lichess tab, as its pill does.
    pub(crate) fn show_lichess(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::StudiesTab(Some(StudiesTab::Lichess)),
        );
        self.load_lichess(false, window, cx);
        window.refresh();
    }

    fn connected(cx: &App) -> bool {
        !crate::accounts::handle(cx).read(cx).connected().is_empty()
    }

    /// A small board picturing a position in a study's card, made once per position.
    fn preview(&mut self, fen: &str, cx: &mut Context<Self>) -> Entity<ChessBoard> {
        let state = || BoardState {
            corners: widgets::card_picture_corners(),
            ..BoardState::preview(fen, Default::default(), Color::White, None)
        };
        self.previews.board(fen.to_string(), state, cx)
    }

    /* ── Opening and starting studies ─────────────────────────────────── */

    /// Show a study on the analysis board; never silently throw away an unsaved board.
    fn open(id: String, window: &mut Window, cx: &mut App) {
        kchess_ui_board::analysis::open(kchess_ui_board::analysis::Open::Study(id), window, cx);
    }

    /// `New study`: an empty board, kept as a study at once.
    pub(crate) fn create(window: &mut Window, cx: &mut App) {
        let name = Self::library(cx)
            .read(cx)
            .fresh_name(text::studies::UNTITLED_STUDY.as_str());
        kchess_ui_board::analysis::open(
            kchess_ui_board::analysis::Open::NewStudy(name),
            window,
            cx,
        );
    }

    /// Practice → Repertoire on this study.
    fn drill(id: String, window: &mut Window, cx: &mut App) {
        kchess_ui_nav::link::follow(kchess_ui_nav::link::Link::TrainStudy(id), window, cx);
    }

    /// Send a command and show its answer; a failure is a notification.
    fn run(
        command: StudyCommandFields,
        window: &mut Window,
        cx: &mut App,
        then: impl FnOnce(StudyCommandResult, &mut Window, &mut App) + 'static,
    ) {
        let library = Self::library(cx);
        let answer = library.read(cx).command(command);
        window
            .spawn(cx, async move |cx| {
                let result = answer.await;
                cx.update(|window, cx| match result {
                    Ok(result) => {
                        library.update(cx, |library, cx| {
                            library.apply(&result);
                            cx.notify();
                        });
                        then(result, window, cx);
                    }
                    Err(cause) => {
                        kchess_ui_app::notifications::error(None, text::said(&cause), window, cx)
                    }
                })
                .ok();
            })
            .detach();
    }

    fn rename(study: &Study, window: &mut Window, cx: &mut App) {
        let id = study.id.clone();
        ask_name(
            text::studies::RENAME_STUDY,
            &study.name,
            text::studies::RENAME,
            window,
            cx,
            move |name| StudyCommandFields::Rename {
                id: id.clone(),
                name,
            },
        );
    }

    /// Delete a study (or its offline copy); Undo brings it back.
    fn remove(id: String, window: &mut Window, cx: &mut App) {
        Self::run(
            StudyCommandFields::Remove { id },
            window,
            cx,
            |result, window, cx| {
                let Some(removed) = result.removed else {
                    return;
                };
                let name = removed.name.clone();
                window.push_notice(
                    widgets::action_notification(
                        Notice::new().title(text::studies::deleted(&name)),
                        "undo-delete",
                        text::studies::UNDO.as_str(),
                        move |window, cx| {
                            Self::run(
                                StudyCommandFields::Restore {
                                    study: removed.clone(),
                                },
                                window,
                                cx,
                                |_, _, _| {},
                            );
                        },
                    ),
                    cx,
                );
            },
        );
    }

    fn copy_pgn(study: &Study, window: &mut Window, cx: &mut App) {
        cx.write_to_clipboard(ClipboardItem::new_string(document_pgn(study)));
        window.push_notice(text::studies::PGN_COPIED, cx);
    }

    /// Save a study's PGN, every chapter, as a file where the player picks.
    fn save_pgn(study: &Study, window: &mut Window, cx: &mut App) {
        let name: String = study
            .name
            .chars()
            .filter(|c| c.is_alphanumeric() || " _.()+-".contains(*c))
            .take(80)
            .collect();
        let name = if name.trim().is_empty() {
            "study".to_string()
        } else {
            name.trim().to_string()
        };
        let saved = crate::export::save_text(&format!("{name}.pgn"), document_pgn(study), cx);
        window
            .spawn(cx, async move |cx| {
                let Some(saved) = saved.await else {
                    return;
                };
                cx.update(|window, cx| match saved {
                    Ok(path) => window.push_notice(
                        crate::export::saved_notice(text::studies::PGN_SAVED, path),
                        cx,
                    ),
                    Err(cause) => kchess_ui_app::notifications::error(
                        Some(text::studies::COULD_NOT_SAVE_THE_PGN.as_str()),
                        cause,
                        window,
                        cx,
                    ),
                })
                .ok();
            })
            .detach();
    }

    /// Upload a study to Lichess: its changes to the cloud copy it came from, or as a new study.
    fn upload(&mut self, id: String, copy: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = crate::accounts::handle(cx).read(cx).active(cx) else {
            window.push_notice(
                Notice::warning(text::studies::CONNECT_LICHESS_TO_UPLOAD_A_STUDY),
                cx,
            );
            return;
        };
        if self.uploading.is_some() {
            return;
        }
        let library = Self::library(cx);
        let Some(study) = library.read(cx).study(&id).cloned() else {
            return;
        };
        if let Some(cloud) = study
            .cloud
            .as_ref()
            .filter(|cloud| !copy && !cloud.account.eq_ignore_ascii_case(&account))
        {
            let cloud_account = &cloud.account;
            window.push_notice(
                Notice::warning(text::studies::switch_to_to_upload_changes_to(cloud_account)),
                cx,
            );
            return;
        }
        self.uploading = Some(id.clone());
        cx.notify();
        // The board's last edits first, when it shows this study.
        let flushed = kchess_ui_board::analysis::save_study(window, cx);
        let core = cx.global::<AppCore>().clone();
        cx.spawn_in(window, async move |this, cx| {
            let outcome: Result<(), String> = async {
                if let Some(flushed) = flushed {
                    flushed.await.map_err(|cause| text::said(&cause))?;
                }
                let study = this
                    .update(cx, |_, cx| library.read(cx).study(&id).cloned())
                    .ok()
                    .flatten()
                    .ok_or(text::studies::THE_STUDY_IS_GONE)?;
                let uploaded: Vec<String> = study
                    .chapters
                    .iter()
                    .map(|chapter| chapter.id.clone())
                    .collect();
                let (remote, chapters) = push_to_lichess(&core, &study, &account, copy).await?;
                let baseline = chapters
                    .iter()
                    .map(|chapter| chapter.pgn.as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n");
                let marked = this
                    .update(cx, |_, cx| {
                        library.read(cx).command(StudyCommandFields::MarkCloud {
                            id: id.clone(),
                            account: account.clone(),
                            remote_id: remote.clone(),
                            baseline: baseline.clone(),
                            chapters: uploaded.clone(),
                        })
                    })
                    .map_err(|_| text::studies::THE_PAGE_CLOSED.to_string())?;
                let result = marked.await.map_err(|cause| text::said(&cause))?;
                this.update(cx, |_, cx| {
                    library.update(cx, |library, cx| {
                        library.apply(&result);
                        cx.notify();
                    })
                })
                .ok();
                Ok(())
            }
            .await;
            this.update_in(cx, |this, window, cx| {
                this.uploading = None;
                match outcome {
                    Ok(()) => {
                        window.push_notice(Notice::success(text::studies::STUDY_UPLOADED), cx)
                    }
                    Err(cause) => {
                        crate::log::write(
                            Level::Warn,
                            "studies",
                            &format!("Study upload failed: {cause}"),
                        );
                        kchess_ui_app::notifications::error(None, cause, window, cx)
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /* ── Rendering ────────────────────────────────────────────────────── */

    fn header_actions() -> impl IntoElement {
        h_flex()
            .gap(space::S)
            .child(
                Button::new("import-pgn")
                    .outline()
                    .icon(icon("import"))
                    .label(text::studies::IMPORT_PGN)
                    .on_click(|_, window, cx| Self::open_import(window, cx)),
            )
            .child(
                Button::new("new-study")
                    .primary()
                    .icon(icon("plus"))
                    .label(text::studies::NEW_STUDY)
                    .tooltip_with_action(text::studies::NEW_STUDY, &kchess_ui_nav::page::New, None)
                    .on_click(|_, window, cx| Self::create(window, cx)),
            )
    }

    fn menu(&self, study: &Study) -> impl IntoElement {
        let id = study.id.clone();
        let name = study.name.clone();
        let cloud = study.cloud.is_some();
        let can_copy = uploadable_as_copy(study);
        let busy = self.uploading.is_some();
        let study = study.clone();
        Button::new(SharedString::from(format!("study-menu-{id}")))
            .ghost()
            .small()
            .size(kchess_ui::widgets::ICON_TARGET)
            .icon(icon("ellipsis-vertical"))
            .accessibility_label(text::studies::actions_for(&name))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let (open, drill, rename, duplicate, copy, save, upload, remove) = (
                    id.clone(),
                    id.clone(),
                    study.clone(),
                    id.clone(),
                    study.clone(),
                    study.clone(),
                    id.clone(),
                    id.clone(),
                );
                let menu = menu
                    .item(
                        PopupMenuItem::new(text::DROP_TO_OPEN)
                            .icon(icon("external-link"))
                            .on_click(move |_, window, cx| Self::open(open.clone(), window, cx)),
                    )
                    .item(
                        PopupMenuItem::new(text::studies::DRILL_AS_REPERTOIRE)
                            .icon(icon("graduation-cap"))
                            .on_click(move |_, window, cx| Self::drill(drill.clone(), window, cx)),
                    )
                    .separator()
                    .item(
                        PopupMenuItem::new(text::studies::RENAME_2)
                            .icon(icon("pencil"))
                            .on_click(move |_, window, cx| Self::rename(&rename, window, cx)),
                    )
                    .item(
                        PopupMenuItem::new(text::studies::DUPLICATE)
                            .icon(icon("copy"))
                            .on_click(move |_, window, cx| {
                                Self::run(
                                    StudyCommandFields::Duplicate {
                                        id: duplicate.clone(),
                                    },
                                    window,
                                    cx,
                                    |_, _, _| {},
                                )
                            }),
                    )
                    .item(
                        PopupMenuItem::new(text::studies::COPY_PGN)
                            .icon(icon("file-text"))
                            .on_click(move |_, window, cx| Self::copy_pgn(&copy, window, cx)),
                    )
                    .item(
                        PopupMenuItem::new(text::studies::SAVE_PGN)
                            .icon(icon("download"))
                            .on_click(move |_, window, cx| Self::save_pgn(&save, window, cx)),
                    );
                let menu = if can_copy {
                    menu.item(
                        PopupMenuItem::new(text::studies::UPLOAD_A_NEW_CLOUD_COPY)
                            .icon(icon("cloud-upload"))
                            .disabled(busy)
                            .on_click(move |_, window, cx| {
                                if let Some(page) = kchess_ui_nav::shell::view::<StudiesPage>(cx) {
                                    let id = upload.clone();
                                    page.update(cx, |page, cx| page.upload(id, true, window, cx));
                                }
                            }),
                    )
                } else {
                    menu
                };
                menu.separator().item(
                    PopupMenuItem::new(remove_label(cloud))
                        .icon(icon("trash-2"))
                        .on_click(move |_, window, cx| Self::remove(remove.clone(), window, cx)),
                )
            })
    }

    /// The rows' heights as measured (`ZERO` for a row not yet made), and the grid's height.
    #[cfg(any(test, feature = "test-support"))]
    pub fn grid_layout(&self) -> (Vec<Pixels>, Pixels) {
        (
            self.row_heights.borrow().heights.clone(),
            self.grid.bounds().size.height,
        )
    }

    /// Scroll the page as only the page itself would, with no new frame asked for (a scroll by
    /// the wheel asks for one).
    #[cfg(any(test, feature = "test-support"))]
    pub fn scroll_to_top(&self) {
        self.scroll.set_offset(point(px(0.), px(0.)));
    }

    /// The PGNs whose summaries are kept, in order.
    #[cfg(any(test, feature = "test-support"))]
    pub fn kept_summaries(&self) -> Vec<String> {
        let mut kept: Vec<String> = self
            .summaries
            .borrow()
            .values()
            .map(|kept| kept.pgn.clone())
            .collect();
        kept.sort();
        kept
    }

    /// How many studies' summaries and search texts were made.
    #[cfg(any(test, feature = "test-support"))]
    pub fn summaries_made(&self) -> usize {
        self.summaries_made.get()
    }

    /// `study`'s kept summary and search text, made first if it has none or its PGN or name
    /// changed; `read` reads them.
    fn kept<T>(&self, study: &Study, read: impl FnOnce(&Kept) -> T) -> T {
        let mut summaries = self.summaries.borrow_mut();
        let current = summaries
            .get(&study.id)
            .is_some_and(|kept| kept.pgn == study.pgn && kept.name == study.name);
        if !current {
            #[cfg(any(test, feature = "test-support"))]
            self.summaries_made.set(self.summaries_made.get() + 1);
            let made = summary(&study.pgn);
            let text = search_text(&study.name, made.as_ref());
            summaries.insert(
                study.id.clone(),
                Kept {
                    pgn: study.pgn.clone(),
                    name: study.name.clone(),
                    summary: made,
                    text,
                },
            );
        }
        read(&summaries[&study.id])
    }

    /// A study's summary, kept while the study is listed.
    fn summary(&self, study: &Study) -> Option<StudySummary> {
        self.kept(study, |kept| kept.summary.clone())
    }

    /// Let go of what is kept for studies no longer listed, as the library or the search
    /// changes: the summaries of studies no longer in the library (an edited study's are made
    /// again when next asked for), and the pictures of studies not found (those of found studies
    /// scrolled out of view are kept for when they come back).
    fn let_go(&mut self, cx: &App) {
        let items = Self::library(cx).read(cx).shared_items();
        let listed: std::collections::HashSet<&str> =
            items.iter().map(|study| study.id.as_str()).collect();
        self.summaries
            .get_mut()
            .retain(|id, _| listed.contains(id.as_str()));
        let query = self.search.read(cx).value().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let found: Vec<&Study> = items
            .iter()
            .filter(|study| self.kept(study, |kept| found_in(&kept.text, &words)))
            .collect();
        // With none found, no pictures are drawn, and those kept stay for when the search clears.
        if found.is_empty() {
            return;
        }
        let pictured: std::collections::HashSet<String> = found
            .iter()
            .filter_map(|study| self.summary(study).map(|summary| summary.fen))
            .collect();
        self.previews.retain(|fen| pictured.contains(fen));
    }

    fn render_device(
        &mut self,
        width: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let library = Self::library(cx);
        let (items, error) = {
            let library = library.read(cx);
            (
                library.shared_items(),
                library.error.as_ref().map(text::said),
            )
        };
        // Named and announced, so a screen reader reads why too.
        let error_line = error.clone().map(|error| {
            div()
                .id("studies-error")
                .test_support()
                .aria_label(error.clone())
                .relative()
                .mb(space::M)
                .text_size(font::LARGE)
                .text_color(palette.error)
                .child(widgets::live_region("studies-error-spoken", error.clone()))
                .child(error)
        });
        if items.is_empty() {
            return v_flex()
                .children(error_line)
                .when(error.is_none(), |page| page.child(no_studies(palette)))
                .into_any_element();
        }
        let query = self.search.read(cx).value().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let found: Vec<String> = words.iter().map(|word| word.to_string()).collect();
        let by_name = crate::prefs::get(cx).studies_sort == Some(StudiesSort::Name);
        let mut studies: Vec<&Study> = items
            .iter()
            .filter(|study| self.kept(study, |kept| found_in(&kept.text, &words)))
            .collect();
        sort_studies(&mut studies, by_name);
        let toolbar =
            h_flex()
                .flex_wrap()
                .gap(space::S)
                .mb(space::L)
                .child(div().flex_1().min_w(px(192.)).child(widgets::search_input(
                    &self.search,
                    text::studies::SEARCH_STUDIES,
                )))
                .child(div().w(px(176.)).child(
                    Select::new(&self.sort).accessibility_label(text::studies::SORT_STUDIES),
                ))
                .child(widgets::caption(
                    text::studies::of(items.len(), MAX_STUDIES),
                    palette,
                ));
        let body = if studies.is_empty() {
            div()
                .py(space::XXXXL)
                .text_center()
                .text_color(palette.text_muted)
                .child(text::studies::no_study_matches(
                    self.search.read(cx).value(),
                ))
                .into_any_element()
        } else {
            self.render_cards(studies, found, width, window, cx)
        };
        v_flex()
            .child(toolbar)
            .children(error_line)
            .child(body)
            .into_any_element()
    }
}

/// No studies yet: make one, or import a PGN.
fn no_studies(palette: &Palette) -> impl IntoElement + use<> {
    widgets::card(palette).child(
        widgets::empty_state(
            icon("library-big"),
            text::studies::NO_STUDIES_YET,
            text::studies::A_STUDY_KEEPS_GAMES_AND_LINES,
            palette,
        )
        .child(
            h_flex()
                .justify_center()
                .gap(space::S)
                .mt(space::S)
                .child(
                    Button::new("empty-new-study")
                        .primary()
                        .icon(icon("plus"))
                        .label(text::studies::NEW_STUDY)
                        .on_click(|_, window, cx| StudiesPage::create(window, cx)),
                )
                .child(
                    Button::new("empty-import")
                        .outline()
                        .icon(icon("import"))
                        .label(text::studies::IMPORT_PGN)
                        .on_click(|_, window, cx| StudiesPage::open_import(window, cx)),
                ),
        ),
    )
}

/// Upload `study` to Lichess as `account`: its edits to the cloud study it is linked to, or as a
/// new one (`copy`, or when it has none or its chapters changed). Answers the study's id there
/// and its chapters as Lichess holds them.
async fn push_to_lichess(
    core: &AppCore,
    study: &Study,
    account: &str,
    copy: bool,
) -> Result<(String, Vec<kchess_contracts::types::ChapterInput>), String> {
    let pgn = document_pgn(study);
    let linked = study.cloud.as_ref().filter(|cloud| {
        !copy && !cloud.structure_changed && cloud.account.eq_ignore_ascii_case(account)
    });
    let reconnect = || text::studies::connect_again_to_allow_study_access(account);
    let (remote, synced) = if let Some(cloud) = linked {
        let remote = cloud.id.clone();
        let synced = core
            .request(calls::build(|| {
                Ok(calls::SyncLichessStudy {
                    request: StudySyncRequest::new(StudySyncRequestFields {
                        account: account.to_string(),
                        study_id: remote.clone(),
                        baseline: cloud.downloaded_pgn.clone(),
                        pgn,
                    })?,
                })
            }))
            .await
            .map_err(|cause| cause.message)?;
        (remote, Some(synced.done().ok_or_else(reconnect)?))
    } else {
        let name: String = study.name.chars().take(100).collect();
        let exported = core
            .request(calls::build(|| {
                Ok(calls::ExportToLichessStudy {
                    account: Username::new(account.to_string())?,
                    study_id: StudyId::default(),
                    name: ChapterName::new(name)?,
                    pgn: PgnText::new(pgn)?,
                })
            }))
            .await
            .map_err(|cause| cause.message)?;
        (exported.done().ok_or_else(reconnect)?.id, None)
    };
    let chapters = match synced {
        Some(chapters) => chapters,
        None => {
            core.request(calls::build(|| {
                Ok(calls::LichessStudyChapters {
                    account: Username::new(account.to_string())?,
                    id: LichessId::new(remote.clone())?,
                })
            }))
            .await
            .map_err(|cause| cause.message)?
            .done()
            .ok_or_else(|| {
                String::from(text::studies::UPLOADED_BUT_STUDY_ACCESS_NEEDS_RECONNECTION)
            })?
            .chapters
        }
    };
    Ok((remote, chapters))
}

impl Render for StudiesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let connected = Self::connected(cx);
        let lichess = on_lichess_tab(connected, crate::prefs::get(cx).studies_tab);
        let count = Self::library(cx).read(cx).items().len();
        let width = self.area.size().width;
        let width = if width > px(0.) {
            width
        } else {
            window.viewport_size().width - px(400.)
        };
        let body = if lichess {
            self.render_lichess(width, cx, &palette)
        } else {
            self.render_device(width, window, cx, &palette)
        };
        div()
            .id("studies")
            .size_full()
            .track_focus(&self.focus)
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .child(
                v_flex()
                    .px(side_padding(window))
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .when(connected, |page| {
                        page.child(div().mb(space::XL).child(widgets::header_pills(
                            "studies-tabs",
                            vec![
                                Pill {
                                    icon: Some(icon("hard-drive")),
                                    label: text::studies::on_this_device_2(count).into(),
                                    badge: None,
                                    disabled: false,
                                },
                                Pill {
                                    icon: Some(icon("cloud")),
                                    label: text::NAV_LICHESS.into(),
                                    badge: None,
                                    disabled: false,
                                },
                            ],
                            usize::from(lichess),
                            {
                                let page = cx.entity().downgrade();
                                move |index, window, cx| {
                                    crate::prefs::set(
                                        cx,
                                        crate::prefs::ViewPreference::StudiesTab(Some(
                                            if index == 1 {
                                                StudiesTab::Lichess
                                            } else {
                                                StudiesTab::Device
                                            },
                                        )),
                                    );
                                    if index == 1 {
                                        page.update(cx, |page, cx| {
                                            page.load_lichess(false, window, cx)
                                        })
                                        .ok();
                                    }
                                    window.refresh();
                                }
                            },
                            &palette,
                        )))
                    })
                    // Under the tabs, as Puzzles has them: above, the actions shown on one tab and
                    // not the other moved the tabs 52 px under the pointer that switched them.
                    .when(count > 0 || lichess, |page| {
                        page.child(
                            h_flex()
                                .justify_row_end()
                                .mb(space::XL)
                                .child(Self::header_actions()),
                        )
                    })
                    .child(div().relative().child(self.area.probe(cx)).child(body)),
            )
    }
}

/// The Studies page's header actions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    New,
    Import,
}

impl kchess_ui_nav::page::PageAction for Action {
    fn info(&self) -> kchess_ui_nav::page::ActionInfo {
        use kchess_ui_nav::page::{ActionInfo, ActionRole};
        match self {
            Action::New => ActionInfo::new(
                "studies:new",
                text::studies::NEW_STUDY,
                "plus",
                "create chapter",
            )
            .role(ActionRole::New),
            Action::Import => ActionInfo::new(
                "studies:import",
                text::studies::IMPORT_PGN,
                "import",
                "paste games study",
            ),
        }
    }
}

impl PageView for StudiesPage {
    const PAGE: kchess_ui_nav::page::Page = kchess_ui_nav::page::Page::Studies;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        StudiesPage::new(window, cx)
    }

    fn shown(this: &Entity<Self>, _again: bool, window: &mut Window, cx: &mut App) {
        this.update(cx, |studies, cx| studies.shown(window, cx));
    }

    fn search_fields(&self) -> Vec<Entity<InputState>> {
        vec![self.search.clone()]
    }

    fn actions(&self, _: &App) -> Vec<Action> {
        vec![Action::New, Action::Import]
    }

    fn act(_this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        match action {
            Action::New => StudiesPage::create(window, cx),
            Action::Import => StudiesPage::open_import(window, cx),
        }
    }
}

/// Studies at its Lichess tab: the connected account's own studies.
pub fn open_lichess(window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::show::<StudiesPage>(window, cx, |studies, window, cx| {
        studies.show_lichess(window, cx)
    });
}

// Asking a study's name, which the analysis board's study bar does too (`crates/kchess-ui-app`).
pub use crate::studies::ask_name;

#[cfg(test)]
mod tests;
