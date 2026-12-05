//! The Home page: where to start, the position you left, what practice is due today, the recent
//! games played here, and connecting Lichess.
//! It reads the unfinished computer game, what is due and the accounts again each time it is
//! shown.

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

use kchess_ui::{dates, theme};
use kchess_ui_app::live::Live;
use kchess_ui_app::{accounts, core, loading, log, network, played, settings};
use kchess_ui_board::{board, game, rating_history, widgets};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Variant;
use kchess_contracts::calls;
use kchess_contracts::types::{ComputerSession, HistoryKind, PlayedGame, SessionDocument};
use kchess_domain::variant::Setup;
use kchess_ui_nav::page::PageView;
use shakmaty::{Color, Position as _};

use crate::board::ChessBoard;
use crate::core::AppCore;
use crate::game::view;
use crate::played::PlayedHandle;
use crate::theme::{Palette, radii};
use crate::widgets::KeyboardFocus as _;
use crate::widgets::Pressable as _;
use kchess_domain::games::Host;
use kchess_domain::games::computer::ComputerGame;
use kchess_domain::training::today::{Due, Today};
use kchess_ui::icon;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::Page;
use kchess_ui_nav::play_layout::{Measured, PAGE_BOTTOM, PAGE_TOP, column_width, side_padding};

// Its activity card is public for the end-to-end tests, which read it through
// `HomePage::activity` (`test-support`), and reachable only with that feature.
#[cfg_attr(
    not(feature = "test-support"),
    allow(unreachable_pub, reason = "public for the end-to-end tests")
)]
mod lichess;

/// A game's variant by name, when it is not standard chess.
fn variant_of(game: &PlayedGame) -> Option<String> {
    (game.setup.variant != Variant::Standard).then(|| game.setup.variant.label().to_string())
}

/// Recent games on Home.
const RECENT: usize = 6;
/// A tile's narrowest width; two of them share a row when they fit, else one.
const TILE: Pixels = px(200.);
const TILE_HEIGHT: Pixels = px(56.);
/// The board's side, and the smaller one beside its details in a narrow window.
const BOARD: Pixels = px(300.);
const BOARD_SMALL: Pixels = px(200.);
/// The widest Home grows; past it, the page keeps to the middle.
const CONTENT_MAX: Pixels = px(1280.);
/// Gaps between the cards in a group, and between the board's card and the rest.
const GAP: Pixels = px(12.);
const COLUMN_GAP: Pixels = px(24.);

pub struct HomePage {
    /// The computer game left unfinished, and how Home names it.
    continue_game: Option<(Unfinished, ComputerSession)>,
    /// The unfinished computer game as the profile keeps it, read again whenever it changes.
    continue_live: Entity<Live<calls::Session>>,
    /// The position on the board, and what it was drawn from.
    board: Option<(String, Entity<ChessBoard>)>,
    /// The last game's opening, by the game and its length, worked out once.
    last_opening: Option<((String, usize), Option<String>)>,
    /// Your Lichess activity, once an account is connected (else a Chess.com player's), and the
    /// account it shows.
    activity: Option<(String, Entity<lichess::LichessActivity>)>,
    /// The newest played games (`RECENT`), as of a revision of the played games: Home drew them
    /// by sorting every played game on every frame.
    recent: std::cell::RefCell<(Option<u64>, Vec<PlayedGame>)>,
    /// What practice is due, as of the last read, and that read: the latest one alone counts.
    today: Today,
    today_read: loading::Epoch,
    /// The page's content, as last laid out: it, not the window, decides what goes beside what.
    area: Measured,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for HomePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// An unfinished computer game as Home names it: the opponent, and where the game stands.
struct Unfinished {
    /// "Stockfish · Club Player", and its strength, "~1600".
    opponent: (String, Option<String>),
    /// "Move 3", "You play White", "Your move".
    state: Vec<String>,
}

/// The level, the move to play, your side and whose turn it is, as the game holds them.
fn continue_line(session: &ComputerSession) -> Option<Unfinished> {
    let host = Host {
        now: 0.,
        allowed: true,
        ready: false,
    };
    let game = ComputerGame::resume(Some(session.clone().into()), &host).ok()?;
    let moves = game.moves();
    if moves.is_empty() || game.over() {
        return None;
    }
    let side = if game.color() == Color::Black {
        "Black"
    } else {
        "White"
    };
    // Whose move it is and the move number, from the position reached: a game started from a
    // position (Black to move, or at move 30) does not count from the usual start. White moves
    // on even plies when the position cannot be replayed.
    let (to_move, number) = view::position_at(game.setup(), moves, moves.len()).map_or_else(
        || {
            let even = moves.len().is_multiple_of(2);
            (Color::from_white(even), moves.len() / 2 + 1)
        },
        |reached| (reached.turn(), reached.fullmoves().get() as usize),
    );
    let level = crate::game::engine_level(game.level());
    let name = level.map_or("", |level| level.label.as_str());
    let strength = level.map(|level| match level.elo {
        Some(elo) => format!("~{}", kchess_domain::js::number_to_string(elo)),
        None => "Full strength".to_string(),
    });
    // A variant is named first, as the game page names it.
    let variant = Some(game.setup().variant)
        .filter(|variant| *variant != kchess_domain::variant::Variant::Standard)
        .map(|variant| variant.label().to_string());
    Some(Unfinished {
        opponent: (format!("Stockfish · {name}"), strength),
        state: variant
            .into_iter()
            .chain([
                format!("Move {number}"),
                format!("You play {side}"),
                if to_move == game.color() {
                    "Your move"
                } else {
                    "Stockfish to move"
                }
                .to_string(),
            ])
            .collect(),
    })
}

/// "Oct 22": the day a game started, in local time.
fn short_date(millis: f64) -> String {
    crate::dates::local_format(millis, "%b %-d")
}

/// Home's buttons, as Quick Pick offers them; its Sync games is the app's own _Sync Lichess
/// games_ there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    /// The last game, open in Game history.
    Review,
}

/// Your newest `limit` saved games, newest first; the chess clock's are not games to show.
/// Only those are copied: Home reads this on every render, and up to 500 games are saved.
fn played_games(cx: &App, limit: usize) -> Vec<PlayedGame> {
    newest(cx.global::<PlayedHandle>().0.read(cx).games(), limit)
}

/// The newest `limit` of `games`, newest first, without the chess clock's sessions.
fn newest(games: &[PlayedGame], limit: usize) -> Vec<PlayedGame> {
    let mut games: Vec<&PlayedGame> = games
        .iter()
        .filter(|game| game.source != HistoryKind::Clock)
        .collect();
    games.sort_by(|a, b| b.started_at.total_cmp(&a.started_at));
    games.into_iter().take(limit).cloned().collect()
}

/// The account whose activity Home shows: the one chosen to play online (`active`), else the
/// first Chess.com player's games.
fn shown_account(
    active: Option<String>,
    chesscom: &[kchess_contracts::types::ChesscomAccount],
) -> Option<String> {
    active.or_else(|| {
        chesscom
            .first()
            .map(|player| kchess_domain::chesscom::account_of(&player.username))
    })
}

/// What the board's card says of its game: the opponent and their strength, the line under it,
/// and the game it opens.
type Shown = (
    Option<(String, Option<String>)>,
    Option<AnyElement>,
    Option<String>,
);

/// The board's game named beside it: the opponent, their strength muted after the name and
/// dropping to the next line whole, then the line under them.
fn about(
    title: Option<(String, Option<String>)>,
    detail: Option<AnyElement>,
    palette: &Palette,
) -> Div {
    v_flex()
        .min_w_0()
        .gap(px(2.))
        // The strength follows the name, muted, and drops to the next line whole.
        .children(title.map(|(name, strength)| {
            h_flex()
                .flex_wrap()
                .items_baseline()
                .gap_x(px(6.))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.highlighted)
                        .child(name),
                )
                .children(strength.map(|strength| {
                    div()
                        .whitespace_nowrap()
                        .text_color(palette.text_muted)
                        .child(strength)
                }))
        }))
        .children(detail.map(|detail| {
            div()
                .mt(px(2.))
                .text_size(px(13.))
                .text_color(palette.text_muted)
                .child(detail)
        }))
}

impl HomePage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> HomePage {
        let played = cx.global::<PlayedHandle>().0.clone();
        // The last game's opening shows only while opening names are.
        let settings = cx.global::<crate::settings::SettingsHandle>().0.clone();
        // The account whose activity shows, as the accounts and the account chosen are now.
        let now = |cx: &App| {
            let accounts = crate::accounts::handle(cx).read(cx);
            shown_account(accounts.active(cx), accounts.chesscom())
        };
        let continue_live = Live::new(
            calls::Session {
                kind: kchess_contracts::types::SessionKind::Computer,
            },
            "library",
            cx,
        );
        let mut page = HomePage {
            continue_game: None,
            continue_live: continue_live.clone(),
            board: None,
            last_opening: None,
            activity: None,
            recent: Default::default(),
            today: Today::default(),
            today_read: loading::Epoch::default(),
            area: Measured::default(),
            focus: cx.focus_handle(),
            _subscriptions: vec![
                cx.observe(&played, |home, _, cx| {
                    home.sync_card(cx);
                    cx.notify();
                }),
                // The activity follows the accounts, and the one chosen to play online.
                cx.observe_in(
                    &crate::accounts::handle(cx),
                    window,
                    move |home, _, window, cx| {
                        home.follow_activity(now(cx), window, cx);
                        cx.notify();
                    },
                ),
                cx.observe_global_in::<kchess_ui_app::prefs::Preferences>(
                    window,
                    move |home, window, cx| home.follow_activity(now(cx), window, cx),
                ),
                cx.observe(&settings, |_, _, cx| cx.notify()),
                // Another window started or ended a game against the computer.
                cx.observe(&continue_live, |home, live, cx| {
                    home.adopt_continue(live, cx)
                }),
            ],
        };
        page.follow_activity(now(cx), window, cx);
        page.sync_card(cx);
        page.refresh(cx);
        page
    }

    /// Show `account`'s activity (`shown_account`), loading it when the account changed.
    fn follow_activity(
        &mut self,
        account: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(account) = account else {
            if self.activity.take().is_some() {
                cx.notify();
            }
            return;
        };
        if self
            .activity
            .as_ref()
            .is_some_and(|(shown, _)| *shown == account)
        {
            return;
        }
        let view = self
            .activity
            .take()
            .map(|(_, view)| view)
            .unwrap_or_else(|| cx.new(|cx| lichess::LichessActivity::new(window, cx)));
        view.update(cx, |view, cx| view.load(&account, cx));
        self.activity = Some((account, view));
        cx.notify();
    }

    /// The board you left (or last played), what it is, and what to do with it.
    fn now_card(
        &self,
        latest: Option<&PlayedGame>,
        stacked: bool,
        palette: &Palette,
        cx: &App,
    ) -> Div {
        let board = self.board.as_ref().map(|(_, board)| board.clone());
        // What the board shows: its title, the line under it, and the game it opens.
        let (title, detail, opens) = match (&self.continue_game, latest) {
            (Some((game, _)), _) => (
                Some(game.opponent.clone()),
                // Beside the smaller board, a line each.
                Some(if stacked {
                    v_flex().children(game.state.clone()).into_any_element()
                } else {
                    widgets::dotted(game.state.clone()).into_any_element()
                }),
                None,
            ),
            // The last game, as its row in Recent games says it: who won, and against whom; and
            // the opening it was.
            (None, Some(game)) => self.last_game(game, palette, cx),
            (None, None) => (None, None, None),
        };
        let unfinished = self.continue_game.is_some();
        let side_length = if stacked { BOARD_SMALL } else { BOARD };
        let board_label = title.as_ref().map_or_else(
            || "Play the computer".into(),
            |(name, strength)| match strength {
                Some(strength) => format!("{name} · {strength}"),
                None => name.clone(),
            },
        );
        let board_game = opens.clone();
        let board_view = div()
            .id("home-board")
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(board_label)
            .size(side_length)
            .flex_none()
            .cursor_pointer()
            // Its own corners, which the ring follows.
            .rounded(theme::radii::BOX)
            .pressable_ring(palette)
            .on_click(move |_, window, cx| match &board_game {
                Some(id) => kchess_ui_nav::link::follow(Link::PlayedGame(id.clone()), window, cx),
                None => kchess_ui_nav::shell::open(Page::Computer, window, cx),
            })
            .children(board);
        let primary = Button::new(if unfinished {
            "home-continue"
        } else {
            "home-play"
        })
        .primary()
        .icon(icon(if unfinished { "play" } else { "bot" }))
        .label(if unfinished {
            "Continue"
        } else {
            "Play the computer"
        })
        .on_click(|_, window, cx| kchess_ui_nav::shell::open(Page::Computer, window, cx));
        let review = opens.map(|id| {
            Button::new("home-review")
                .outline()
                .label("Review")
                .on_click(move |_, window, cx| {
                    kchess_ui_nav::link::follow(Link::PlayedGame(id.clone()), window, cx)
                })
        });
        let has_about = title.is_some();
        let about = about(title, detail, palette);
        // Side by side under the board; stacked beside the smaller one.
        let actions = if stacked {
            v_flex()
                // A button's width, not the card's, in a wide window.
                .w_full()
                .max_w(px(320.))
                .gap(px(8.))
                .child(primary.w_full())
                .children(review.map(|review| review.w_full()))
        } else {
            h_flex()
                .gap(px(8.))
                .child(div().flex_1().child(primary.w_full()))
                .children(review)
        };
        let now = widgets::card(palette).p(px(16.)).flex_none();
        if stacked {
            now.child(
                h_flex().items_start().gap(px(16.)).child(board_view).child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .self_stretch()
                        .gap(px(14.))
                        // With nothing to name, the action stands level with the board's middle.
                        .when(!has_about, |side| side.justify_center())
                        .when(has_about, |side| side.child(about).child(div().flex_1()))
                        .child(actions),
                ),
            )
        } else {
            now.w(side_length + px(34.))
                .gap(px(14.))
                .child(board_view)
                .when(has_about, |card| card.child(about))
                .child(div().flex_1())
                .child(actions)
        }
    }

    /// The last game, as its row in Recent games says it: who won, and against whom; and the
    /// opening it was. With the game it opens.
    fn last_game(&self, game: &PlayedGame, palette: &Palette, cx: &App) -> Shown {
        // A variant game is named by its variant, as its row is; a standard one by its
        // opening, while opening names are shown.
        let opening = variant_of(game).or_else(|| {
            self.last_opening
                .as_ref()
                .and_then(|(_, name)| name.clone())
                .filter(|_| kchess_ui_board::game_rows::opening_names_shown(cx))
        });
        (
            Some((kchess_ui_board::game_rows::opponent(game), None)),
            Some(
                v_flex()
                    .gap(px(6.))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(kchess_ui_board::game_rows::badge(
                                game.outcome(),
                                None,
                                palette,
                            ))
                            .child(short_date(game.started_at)),
                    )
                    .children(opening.map(|opening| {
                        div()
                            .id("home-opening")
                            .test_support()
                            .truncate()
                            .aria_label(opening.clone())
                            .child(opening)
                    }))
                    .into_any_element(),
            ),
            Some(game.id.clone()),
        )
    }

    /// What the board's card shows, worked out when the unfinished game is read and when the
    /// played games change, not while drawing: the board, with the game you left, else the last
    /// one you finished (seen from your side), else the starting position; and the last game's
    /// opening.
    fn sync_card(&mut self, cx: &mut Context<Self>) {
        let latest = self.with_recent(cx, |games| games.first().cloned());
        if let Some(game) = &latest {
            let key = (game.id.clone(), game.moves.len());
            if self
                .last_opening
                .as_ref()
                .is_none_or(|(seen, _)| *seen != key)
            {
                self.last_opening = Some((key, kchess_ui_board::game_rows::opening_name(game)));
            }
        }
        let session = self.continue_game.as_ref().map(|(_, session)| session);
        let (setup, moves, side) = match (session, &latest) {
            (Some(session), _) => (session.setup.clone(), session.moves.clone(), session.color),
            (None, Some(game)) => (
                game.setup.clone(),
                game.moves.clone(),
                game.player_side().unwrap_or(Color::White),
            ),
            (None, None) => (Setup::standard_at(""), Vec::new(), Color::White),
        };
        let drawn = format!("{setup:?}{moves:?}{side:?}");
        if self.board.as_ref().is_none_or(|(shown, _)| *shown != drawn) {
            let mut state = view::board_state(&setup, &moves, moves.len(), side, None);
            state.preview = true;
            self.board = Some((drawn, cx.new(|_| ChessBoard::new(state))));
        }
    }

    /// The newest played games, worked out again only once the played games change.
    fn with_recent<R>(&self, cx: &App, read: impl FnOnce(&[PlayedGame]) -> R) -> R {
        let revision = cx.global::<PlayedHandle>().0.read(cx).revision();
        let mut kept = self.recent.borrow_mut();
        if kept.0 != Some(revision) {
            *kept = (Some(revision), played_games(cx, RECENT));
        }
        read(&kept.1)
    }

    /// The game _Review_ opens: the last one, unless a computer game is left unfinished.
    fn reviewable(&self, cx: &App) -> Option<String> {
        if self.continue_game.is_some() {
            return None;
        }
        self.with_recent(cx, |games| games.first().map(|game| game.id.clone()))
    }

    /// Run an action as its button does, if it is still allowed.
    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            Action::Review => {
                if let Some(id) = self.reviewable(cx) {
                    kchess_ui_nav::link::follow(Link::PlayedGame(id.clone()), window, cx);
                }
            }
        }
    }

    /// The position on the board's card, as a FEN.
    #[cfg(any(test, feature = "test-support"))]
    pub fn board_fen(&self, cx: &App) -> Option<String> {
        let (_, board) = self.board.as_ref()?;
        Some(board.read(cx).state().fen.clone())
    }

    /// The activity card shown, if any.
    #[cfg(any(test, feature = "test-support"))]
    pub fn activity(&self) -> Option<Entity<lichess::LichessActivity>> {
        self.activity.as_ref().map(|(_, view)| view.clone())
    }

    /// Read the unfinished computer game (that session alone: the whole library replays every
    /// played game) and the accounts again (the page was shown).
    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        crate::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
        if let Some((account, activity)) = &self.activity {
            let account = account.clone();
            activity.update(cx, |activity, cx| activity.load(&account, cx));
        }
        self.refresh_continue(cx);
        self.refresh_today(cx);
    }

    /// Read what practice is due again: the library's repertoire schedule and mistakes, and the
    /// endgame drills and puzzles missed; the repertoires' lines are worked out from their studies off the
    /// main thread.
    fn refresh_today(&mut self, cx: &mut Context<Self>) {
        let turn = self.today_read.start();
        let core = cx.global::<AppCore>().clone();
        let (library, missed, puzzles) = (
            core.request(calls::PracticeLibrary {}),
            core.request(calls::RunSchedule {
                kind: kchess_contracts::types::RunKind::Endgame,
            }),
            core.request(calls::PuzzleSchedule {}),
        );
        cx.spawn(async move |this, cx| {
            let (library, missed, puzzles) = match (library.await, missed.await, puzzles.await) {
                (Ok(library), Ok(missed), Ok(puzzles)) => (library, missed, puzzles),
                (Err(cause), _, _) | (_, Err(cause), _) | (_, _, Err(cause)) => {
                    crate::log::write(
                        kchess_contracts::Level::Warn,
                        "home",
                        &format!("Reading what practice is due failed: {}", cause.message),
                    );
                    return;
                }
            };
            let now = kchess_games::now_ms() as f64;
            let today = cx
                .background_spawn(async move {
                    let due = Due {
                        studies: &library.studies,
                        schedule: &library.repertoire_schedule,
                        mistakes: &library.mistakes,
                        endgames: missed
                            .iter()
                            .map(|card| (card.variant.as_str(), &card.card))
                            .collect(),
                        puzzles: puzzles
                            .iter()
                            .map(|card| (&card.puzzle, &card.card))
                            .collect(),
                    };
                    Today::at(&due, now)
                })
                .await;
            this.update(cx, |this, cx| {
                if this.today_read.is_current(turn) {
                    this.today = today;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Read the unfinished computer game again.
    fn refresh_continue(&mut self, cx: &mut Context<Self>) {
        self.continue_live.update(cx, |live, cx| live.refresh(cx));
    }

    /// The unfinished game as last read: the card follows it. A failed read leaves the card as
    /// it was (`Live` logs it); it is not the game being over.
    fn adopt_continue(&mut self, live: Entity<Live<calls::Session>>, cx: &mut Context<Self>) {
        let Some(session) = live.read(cx).value() else {
            return;
        };
        self.continue_game = match session {
            Some(SessionDocument::Computer(session)) => {
                continue_line(session).map(|line| (line, session.clone()))
            }
            _ => None,
        };
        self.sync_card(cx);
        cx.notify();
    }
}

/// Whether the board goes over the rest for a page `width` wide, and how many tiles share a
/// row: the board's card beside two tiles abreast, else the board over tiles four, two or one
/// abreast, as many as fit whole.
fn arrangement(width: Pixels) -> (bool, usize) {
    let card = BOARD + px(34.);
    let stacked = width < card + COLUMN_GAP + TILE * 2. + GAP;
    let tiles_width = if stacked {
        width
    } else {
        width - card - COLUMN_GAP
    };
    let per_row = if stacked && tiles_width >= TILE * 4. + GAP * 3. {
        4
    } else if tiles_width >= TILE * 2. + GAP {
        2
    } else {
        1
    };
    (stacked, per_row)
}

/// A place to start, beside the board.
fn tile(
    id: &'static str,
    glyph: Icon,
    label: &'static str,
    page: Page,
    palette: &Palette,
) -> impl IntoElement {
    h_flex()
        .id(id)
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(label)
        .flex_1()
        .flex_basis(TILE)
        .min_w_0()
        .h(TILE_HEIGHT)
        .gap(px(12.))
        .px(px(12.))
        .rounded(radii::BOX)
        .border_1()
        .bg(palette.elevated)
        .border_color(palette.border)
        .text_color(palette.highlighted)
        .cursor_pointer()
        .pressable_tile(palette)
        .on_click(move |_, window, cx| kchess_ui_nav::shell::open(page, window, cx))
        .child(
            div()
                .flex_none()
                .size(px(32.))
                .rounded(radii::BOX)
                .bg(palette.accented)
                .flex()
                .items_center()
                .justify_center()
                .child(glyph.size(px(16.)).text_color(palette.toned)),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        )
}

impl Render for HomePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let padding = side_padding(window);
        // The probe fills the column, its padding included.
        let width = column_width(window, CONTENT_MAX, self.area.size().width - padding * 2.);
        let (stacked, per_row) = arrangement(width);
        let tiles = tiles(per_row, &palette);

        let mut games = self.with_recent(cx, <[PlayedGame]>::to_vec);
        let now = self.now_card(games.first(), stacked, &palette, cx);
        games.truncate(RECENT);
        // Before the first game there is nothing to list: the board's card already starts one.
        let has_games = !games.is_empty();
        let recent = recent_card(games, &palette);
        let today = (!self.today.is_empty()).then(|| today_card(&self.today, &palette));
        // A connected account's (or Chess.com player's) activity follows; until then, one line to
        // connect it.
        let activity = self.activity.as_ref().map(|(_, view)| view.clone());
        let connect = activity.is_none().then(|| connect_card(cx, &palette));
        let starts = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(16.))
            .child(tiles)
            .children(today)
            .when(has_games, |starts| starts.child(recent));
        // The connect card is one more card in the grid; a connected account's section, with its
        // own heading, stands further off.
        let section_gap = match (connect.is_some(), stacked) {
            (true, true) => px(16.),
            (true, false) => px(24.),
            (false, _) => px(32.),
        };
        div()
            .id("home-page")
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .relative()
                    .w_full()
                    .max_w(CONTENT_MAX + padding * 2.)
                    .mx_auto()
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .px(padding)
                    .gap(section_gap)
                    .child(self.area.probe(cx))
                    .child(if stacked {
                        v_flex().gap(px(16.)).child(now).child(starts)
                    } else {
                        h_flex()
                            .items_stretch()
                            .gap(px(24.))
                            .child(now)
                            .child(starts)
                    })
                    .children(connect)
                    .children(activity),
            )
    }
}

/// The places to start, `per_row` abreast.
fn tiles(per_row: usize, palette: &Palette) -> Div {
    let tiles = [
        tile(
            "home-puzzles",
            icon("puzzle"),
            "Puzzles",
            Page::Puzzles,
            palette,
        )
        .into_any_element(),
        tile(
            "home-analysis",
            icon("microscope"),
            "Analysis board",
            Page::Analysis,
            palette,
        )
        .into_any_element(),
        tile(
            "home-local",
            icon("swords"),
            "Over the board",
            Page::Local,
            palette,
        )
        .into_any_element(),
        tile(
            "home-online",
            icon("globe"),
            "Play on Lichess",
            Page::Online,
            palette,
        )
        .into_any_element(),
    ];
    let mut tiles = tiles.into_iter().peekable();
    let mut rows = Vec::new();
    while tiles.peek().is_some() {
        rows.push(h_flex().gap(GAP).children(tiles.by_ref().take(per_row)));
    }
    v_flex().gap(GAP).children(rows)
}

/// What a row of Today's practice opens.
type Opens = Box<dyn Fn(&mut Window, &mut App)>;

/// What practice is due today: each repertoire with lines due, the mistakes from your games, the
/// endgames and the puzzles you missed, each opening that practice.
/// "1 line", "3 lines".
fn plural(count: usize, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

/// A recent game's name for a screen reader: its players, and its variant when it has one.
fn game_label(game: &PlayedGame) -> String {
    let names = format!("{} vs {}", game.white, game.black);
    match variant_of(game) {
        Some(variant) => format!("{names}, {variant}"),
        None => names,
    }
}

/// What a recent game's row says of it: its variant when it has one, and its length.
fn game_detail(game: &PlayedGame) -> String {
    let count = kchess_ui_board::game_rows::move_count(game.moves.len());
    match variant_of(game) {
        Some(variant) => format!("{variant} · {count}"),
        None => count,
    }
}

fn today_card(today: &Today, palette: &Palette) -> Div {
    let row = |id: ElementId, label: String, count: String, open: Opens| {
        h_flex()
            .id(id)
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(format!("{label}: {count}"))
            .gap(px(12.))
            .px(px(12.))
            .py(px(8.))
            .rounded(radii::BOX)
            .text_size(px(13.))
            .cursor_pointer()
            .pressable(palette)
            .on_click(move |_, window, cx| open(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(label),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(palette.text_muted)
                    .font_features(widgets::tabular())
                    .child(count),
            )
    };
    let repertoires = today.repertoires.iter().enumerate().map(|(index, due)| {
        let (study, color) = (due.study.clone(), due.color);
        let side = if color == Color::White {
            "White"
        } else {
            "Black"
        };
        row(
            ("home-due-repertoire", index).into(),
            format!("{} · {side}", due.name),
            plural(due.due, "line", "lines"),
            Box::new(move |window, cx| {
                kchess_ui_nav::link::follow(
                    Link::ReviewStudy {
                        study: study.clone(),
                        color,
                    },
                    window,
                    cx,
                )
            }),
        )
    });
    let mistakes = (today.mistakes > 0).then(|| {
        row(
            "home-due-mistakes".into(),
            "Your mistakes".into(),
            plural(today.mistakes, "position", "positions"),
            Box::new(|window, cx| kchess_ui_nav::link::follow(Link::Mistakes, window, cx)),
        )
    });
    let endgames = (today.endgames > 0).then(|| {
        row(
            "home-due-endgames".into(),
            "Missed endgames".into(),
            plural(today.endgames, "endgame", "endgames"),
            Box::new(|window, cx| kchess_ui_nav::link::follow(Link::MissedEndgames, window, cx)),
        )
    });
    let puzzles = (!today.puzzles.is_empty()).then(|| {
        let due = today.puzzles.clone();
        row(
            "home-due-puzzles".into(),
            "Missed puzzles".into(),
            plural(due.len(), "puzzle", "puzzles"),
            Box::new(move |window, cx| {
                kchess_ui_nav::link::follow(Link::ReviewPuzzles(due.clone()), window, cx)
            }),
        )
    });
    widgets::card(palette)
        .min_w_0()
        .gap(px(4.))
        .child(
            div()
                .mb(px(4.))
                .child(widgets::heading("Today's practice", palette)),
        )
        .child(
            v_flex()
                .mx(px(-12.))
                .children(repertoires)
                .children(mistakes)
                .children(endgames)
                .children(puzzles),
        )
}

/// The last games played, each opening in Game history.
fn recent_card(games: Vec<PlayedGame>, palette: &Palette) -> Div {
    widgets::card(palette)
        .flex_1()
        .min_w_0()
        .gap(px(4.))
        .child(
            h_flex()
                .justify_between()
                .mb(px(4.))
                .child(widgets::heading("Recent games", palette))
                .child(view_all("home-view-all").on_click(|_, window, cx| {
                    kchess_ui_nav::shell::open(Page::History, window, cx)
                })),
        )
        .child(
            v_flex()
                .mx(px(-12.))
                .children(games.into_iter().enumerate().map(|(index, game)| {
                    let id = game.id.clone();
                    h_flex()
                        .id(("home-game", index))
                        .test_support()
                        .role(Role::Button)
                        .keyboard_focus(palette.primary)
                        .aria_label(game_label(&game))
                        .gap(px(12.))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(radii::BOX)
                        .text_size(px(13.))
                        .cursor_pointer()
                        .pressable(palette)
                        .on_click(move |_, window, cx| {
                            kchess_ui_nav::link::follow(Link::PlayedGame(id.clone()), window, cx)
                        })
                        .child(
                            div()
                                .id(("home-game-outcome", index))
                                .test_support()
                                .flex_none()
                                .child(kchess_ui_board::game_rows::badge(
                                    game.outcome(),
                                    Some(kchess_ui_board::game_rows::BADGE_WIDTH),
                                    palette,
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(kchess_ui_board::game_rows::opponent(&game)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_right()
                                .text_color(palette.text_muted)
                                .child(game_detail(&game)),
                        )
                        .child(
                            div()
                                .w(px(52.))
                                .flex_none()
                                .text_right()
                                .text_color(palette.text_muted)
                                .child(short_date(game.started_at)),
                        )
                })),
        )
}

/// One line to connect a Lichess account, until one is.
fn connect_card(cx: &App, palette: &Palette) -> Div {
    widgets::card(palette).py(px(16.)).child(
        h_flex()
            .flex_wrap()
            .items_center()
            .gap(px(16.))
            .child(
                div()
                    .flex_none()
                    .size(px(36.))
                    .rounded(radii::BOX)
                    .bg(palette.accented)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("chart-line").size(px(18.)).text_color(palette.toned)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(200.))
                    .child(widgets::heading("Lichess", palette))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(palette.text_muted)
                            .child("Your ratings and games"),
                    ),
            )
            .child(widgets::connect_lichess("home-connect", cx).outline()),
    )
}

impl kchess_ui_nav::page::PageAction for Action {
    fn info(&self) -> kchess_ui_nav::page::ActionInfo {
        match self {
            Action::Review => kchess_ui_nav::page::ActionInfo::new(
                "home:review",
                "Review last game",
                "microscope",
                "analyse recent",
            ),
        }
    }
}

impl PageView for HomePage {
    const INFO: kchess_ui_nav::page::PageInfo = kchess_ui_nav::page::PageInfo {
        page: Page::Dashboard,
        label: "Home",
        short: "Home",
        icon: "house",
        group: Some(kchess_ui_nav::page::NavGroup::Home),
        keywords: "start overview",
    };

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        HomePage::new(window, cx)
    }

    /// Home shows the unfinished game and accounts as they are now.
    fn shown(this: &Entity<Self>, _again: bool, _window: &mut Window, cx: &mut App) {
        this.update(cx, |home, cx| home.refresh(cx));
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        if self.reviewable(cx).is_some() {
            vec![Action::Review]
        } else {
            Vec::new()
        }
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |home, cx| home.act(action, window, cx));
    }
}

/// A list card's "View all", its arrow trailing the label.
pub(crate) fn view_all(id: impl Into<ElementId>) -> gpui_kit::component::button::Button {
    widgets::trailing_icon(widgets::text_button(id), "View all", "arrow-right")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use gpui_kit::px;

    use super::{TILE, arrangement, game_detail, game_label, newest, plural};
    use kchess_contracts::types::PlayedGame;

    fn game(id: &str, source: &str, variant: &str, started_at: u64) -> PlayedGame {
        let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        serde_json::from_value(json!({
            "id": id, "source": source, "white": "Ann", "black": "Bo",
            "result": "1-0", "finished": true, "reason": "-", "startedAt": started_at,
            "updatedAt": started_at, "timeControl": "-", "moves": ["e2e4", "e7e5", "g1f3"],
            "setup": { "variant": variant, "fen": fen },
        }))
        .expect("a played game")
    }

    #[test]
    fn recent_games_are_the_newest_without_clock_sessions() {
        let games = [
            game("old", "computer", "standard", 1),
            game("clock", "clock", "standard", 9),
            game("new", "board", "standard", 5),
            game("mid", "computer", "standard", 3),
        ];
        let ids = |shown: Vec<PlayedGame>| -> Vec<String> {
            shown.into_iter().map(|game| game.id).collect()
        };
        assert_eq!(ids(newest(&games, 6)), ["new", "mid", "old"]);
        assert_eq!(ids(newest(&games, 2)), ["new", "mid"]);
        assert!(newest(&[], 6).is_empty());
    }

    #[test]
    fn a_recent_game_names_its_variant_only_when_it_has_one() {
        let standard = game("g", "board", "standard", 1);
        assert_eq!(game_label(&standard), "Ann vs Bo");
        assert_eq!(game_detail(&standard), "2 moves");
        let atomic = game("g", "board", "atomic", 1);
        assert_eq!(game_label(&atomic), "Ann vs Bo, Atomic");
        assert_eq!(game_detail(&atomic), "Atomic · 2 moves");
    }

    #[test]
    fn whats_due_is_counted_in_words() {
        assert_eq!(plural(1, "line", "lines"), "1 line");
        assert_eq!(plural(0, "line", "lines"), "0 lines");
        assert_eq!(plural(12, "puzzle", "puzzles"), "12 puzzles");
    }

    /// Review opens the last game played in History.
    #[gpui_kit::test]
    fn review_opens_the_last_game_in_history(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let game = serde_json::from_value(json!({
            "id": "g", "source": "computer", "white": "You", "black": "Stockfish",
            "result": "1-0", "finished": true, "reason": "-", "startedAt": 1, "updatedAt": 2,
            "timeControl": "-", "moves": ["e2e4", "e7e5"],
            "setup": { "variant": "standard", "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1" },
        }))
        .expect("a played game");
        let (mut app, _script) = kchess_ui_board::testing::Started::scripted(cx);
        let shell = app.with_window(|window, cx| {
            let library = kchess_contracts::types::Library {
                games: vec![game],
                ..Default::default()
            };
            crate::played::init(&library, cx);
            let page = cx.new(|cx| super::HomePage::new(window, cx));
            let shell = std::rc::Rc::new(kchess_ui_nav::testing::OnlyPage::of(page.clone()));
            cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone()));
            page.update(cx, |page, cx| page.act(super::Action::Review, window, cx));
            shell
        });
        assert_eq!(*shell.opened.borrow(), [r#"History:PlayedGame("g")"#]);
    }

    /// The activity is the account chosen to play online's, else the first Chess.com player's.
    #[test]
    fn the_activity_shown_is_the_chosen_accounts_else_a_chesscom_players() {
        let player = |name: &str| kchess_contracts::types::ChesscomAccount {
            username: name.into(),
            added_at: 0,
            last_synced_at: None,
        };
        let players = [player("Hikaru"), player("Magnus")];
        assert_eq!(
            super::shown_account(Some("alice".into()), &players),
            Some("alice".into())
        );
        assert_eq!(
            super::shown_account(None, &players),
            Some(kchess_domain::chesscom::account_of("Hikaru"))
        );
        assert_eq!(super::shown_account(None, &[]), None);
    }

    /// The activity follows the account: another account loads in the same card, the same one
    /// keeps it, and none takes it away.
    #[gpui_kit::test]
    fn the_activity_follows_the_account_shown(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let (mut app, _script) = kchess_ui_board::testing::Started::scripted(cx);
        let page = app.with_window(|window, cx| {
            crate::played::init(&Default::default(), cx);
            cx.new(|cx| super::HomePage::new(window, cx))
        });
        let shown = |app: &mut kchess_ui_board::testing::Started| {
            app.with_window(|_, cx| {
                let page = page.read(cx);
                page.activity
                    .as_ref()
                    .map(|(account, view)| (account.clone(), view.entity_id()))
            })
        };
        let follow = |account: Option<&str>, app: &mut kchess_ui_board::testing::Started| {
            app.with_window(|window, cx| {
                page.update(cx, |page, cx| {
                    page.follow_activity(account.map(str::to_string), window, cx)
                })
            })
        };
        assert_eq!(shown(&mut app), None, "no account, no activity");
        follow(Some("alice"), &mut app);
        let (account, card) = shown(&mut app).expect("alice's activity");
        assert_eq!(account, "alice");
        follow(Some("alice"), &mut app);
        assert_eq!(shown(&mut app), Some(("alice".into(), card)));
        follow(Some("bob"), &mut app);
        assert_eq!(shown(&mut app), Some(("bob".into(), card)), "the same card");
        follow(None, &mut app);
        assert_eq!(shown(&mut app), None);
    }

    /// A 1000px window with the sidebar open leaves Home about 680px: the tiles once shared
    /// what was left beside the board and were cut short ("Analysis bo…").
    #[test]
    fn tiles_are_never_narrower_than_a_tile() {
        assert_eq!(arrangement(px(683.)), (true, 2));
        assert_eq!(arrangement(px(1280.)), (false, 2));
        assert_eq!(arrangement(px(380.)), (true, 1));
        assert_eq!(arrangement(px(769.)), (true, 2));
        for width in (300..1400).step_by(7) {
            let (stacked, per_row) = arrangement(px(width as f32));
            let beside = if stacked { 0. } else { 334. + 24. };
            let room = width as f32 - beside - 12. * (per_row as f32 - 1.);
            assert!(
                per_row == 1 || room / per_row as f32 >= TILE.as_f32(),
                "{width}px fits {per_row} tiles"
            );
        }
    }

    /// The unfinished game's card counts from where it started: a Crazyhouse game from the
    /// analysis board with Black to move at move 4, and the usual start.
    #[test]
    fn an_unfinished_game_says_whose_move_from_its_own_start() {
        let card = |saved: serde_json::Value| {
            let host = kchess_domain::games::Host {
                now: 0.,
                allowed: true,
                ready: false,
            };
            let saved = serde_json::from_value(saved).expect("a saved game");
            let game = kchess_domain::games::computer::ComputerGame::resume(Some(saved), &host)
                .expect("a game");
            super::continue_line(&game.session(0.))
                .expect("an unfinished game")
                .state
        };
        let from_position = json!({
            "version": 2,
            "setup": {
                "variant": "crazyhouse",
                "fen": "rnb1kbnr/ppp1pppp/8/3q4/8/4P3/PPPP1PPP/RNBQKBNR/P b KQkq - 0 3",
            },
            "moves": ["d5e5"],
            "level": "club",
            "color": "black",
        });
        assert_eq!(
            card(from_position),
            [
                "Crazyhouse",
                "Move 4",
                "You play Black",
                "Stockfish to move"
            ]
        );
        let usual = json!({
            "moves": ["e2e4", "e7e5", "g1f3"],
            "level": "club",
            "color": "black",
        });
        assert_eq!(card(usual), ["Move 2", "You play Black", "Your move"]);
    }

    /// A game the computer and you have not begun, or one that is over, is nothing to continue.
    #[test]
    fn only_a_game_begun_and_not_over_is_offered_to_continue() {
        let host = kchess_domain::games::Host {
            now: 0.,
            allowed: true,
            ready: false,
        };
        let line = |saved: serde_json::Value| {
            let saved = serde_json::from_value(saved).expect("a saved game");
            let game = kchess_domain::games::computer::ComputerGame::resume(Some(saved), &host)
                .expect("a game");
            super::continue_line(&game.session(0.)).map(|line| (line.opponent, line.state))
        };
        assert!(line(json!({ "moves": [], "level": "club", "color": "white" })).is_none());
        let fools_mate = ["f2f3", "e7e5", "g2g4", "d8h4"];
        assert!(line(json!({ "moves": fools_mate, "level": "club", "color": "white" })).is_none());
        let (opponent, state) =
            line(json!({ "moves": ["e2e4"], "level": "max", "color": "white" })).expect("a game");
        assert_eq!(opponent.1.as_deref(), Some("Full strength"));
        assert!(opponent.0.starts_with("Stockfish · "), "{opponent:?}");
        assert_eq!(state, ["Move 1", "You play White", "Stockfish to move"]);
    }
}
