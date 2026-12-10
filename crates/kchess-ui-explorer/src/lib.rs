//! The opening explorer and tablebases: the Lichess, Masters and Player
//! databases, the game databases on this computer and the tablebase for a position, as the core
//! looks them up (`positionLookup`), as a list on the analysis board or as a grid of boards
//! beside an opening's line. Its settings are a view preference (`kchess:explorer`).
//!
//! Shared by the pages that show it (Analysis, Openings, the Computer page): it opens a game on
//! the analysis board (`kchess_ui_board::analysis::Open`) and in Guess the move
//! (`kchess_ui_nav::link::Link`) without naming either page.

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

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;
use kchess_ui::relabel::Placeholder as _;

// The app's services, the design system, the board and the layout, under the names this crate's
// modules use.
use kchess_ui::text;
use kchess_ui::{dates, theme};
use kchess_ui_app::{accounts, core, loading, log};
use kchess_ui_board::{board, game, notation};
use kchess_ui_nav::play_layout;

use crate::loading::Epoch;
use futures::FutureExt as _;
use futures::future::LocalBoxFuture;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, Fen, GameDbGameId, GameId};
use kchess_contracts::types::{
    ExplorerGame, LookupMove, LookupOptions, LookupOptionsFields, PositionLookup,
    PositionLookupKind, Speed, TablebaseCategory,
};
use kchess_ui_app::log::ResultExt as _;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::{CoreError, ErrorKind, Level};
use kchess_ui::direction::h_flex;
use shakmaty::Color;

use crate::board::{BoardState, ChessBoard};
use crate::core::AppCore;
use crate::game::STANDARD_FEN;
use crate::game::played::GameOrigin;
use crate::play_layout::Measured;
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use kchess_domain::misc::constants::EXPLORER_RATINGS;
use kchess_domain::variant::Variant;
use kchess_ui::icon;
use kchess_ui_board::analysis::{Open, Opening};
use kchess_ui_board::live_game::Refused;
use kchess_ui_board::widgets::{self, Choice, KeyboardFocus as _, Pill};
use kchess_ui_data::game_db::{self, GameDbHandle};
use kchess_ui_nav::link::Link;

mod draw;
mod prefs;

pub use draw::result_bar;
use draw::*;
use prefs::*;

/// Following moves waits for the board to settle.
const FOLLOW_DELAY: Duration = Duration::from_millis(350);
/// The grid's tiles.
const TILE_MIN: Pixels = px(120.);
const TILE_GAP: Pixels = px(10.);

/// The databases in the order the explorer offers them.
const KINDS: [PositionLookupKind; 5] = [
    PositionLookupKind::Opening,
    PositionLookupKind::Masters,
    PositionLookupKind::Player,
    PositionLookupKind::Database,
    PositionLookupKind::Tablebase,
];

/// The lowest rating of both players a game database's lookup can ask for; 0 is any.
const MIN_ELOS: [u32; 5] = [0, 2000, 2200, 2400, 2600];

fn kind_label(kind: PositionLookupKind) -> &'static str {
    match kind {
        PositionLookupKind::Opening => text::NAV_LICHESS.as_str(),
        PositionLookupKind::Masters => text::explorer::MASTERS.as_str(),
        PositionLookupKind::Player => text::explorer::PLAYER.as_str(),
        PositionLookupKind::Tablebase => text::explorer::TABLEBASE.as_str(),
        PositionLookupKind::Database => text::PAGE_DATABASE_SHORT.as_str(),
    }
}

/// Whether a database holds a variant's positions: Lichess's and a player's games hold every
/// variant, the tablebase Atomic and Antichess endings too, and Masters games none.
fn holds_variant(kind: PositionLookupKind, variant: Variant) -> bool {
    match kind {
        PositionLookupKind::Opening | PositionLookupKind::Player => true,
        PositionLookupKind::Tablebase => matches!(variant, Variant::Atomic | Variant::Antichess),
        PositionLookupKind::Masters | PositionLookupKind::Database => false,
    }
}

/// Whether only the databases that hold variants can answer for a position of `variant`:
/// Chess960 is standard chess from another start, so the masters' games and the tablebase
/// still do.
fn variants_only(variant: Option<Variant>) -> bool {
    variant.is_some_and(|variant| variant != Variant::Chess960)
}

/// Whether database `kind` can answer for a position of `variant` (none: standard chess).
fn answers(kind: PositionLookupKind, variant: Option<Variant>) -> bool {
    !variants_only(variant) || variant.is_some_and(|variant| holds_variant(kind, variant))
}

/// The variant a lookup in `kind` names: the position's, when the database holds it.
fn looked_up_variant(kind: PositionLookupKind, variant: Option<Variant>) -> Option<Variant> {
    variant.filter(|variant| holds_variant(kind, *variant))
}

/// A game database's results' heading: its name (or "Game database" when it is gone), and the
/// player searched for.
fn database_heading(name: Option<String>, player: &str) -> String {
    let name = name.unwrap_or_else(|| text::PAGE_DATABASE.into());
    match player.trim() {
        "" => name,
        player => format!("{name} · {player}"),
    }
}

/// How the explorer shows a position's continuations.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    /// A list of moves on the analysis board, looked up when asked or while following moves.
    List,
    /// A grid of boards beside an opening's line, looked up whenever the position changes.
    /// It offers no tablebase and names each continuation's opening instead of the position's.
    Grid,
}

impl Layout {
    fn always_follows(self) -> bool {
        self == Layout::Grid
    }

    fn offers(self, kind: PositionLookupKind) -> bool {
        self == Layout::List || kind != PositionLookupKind::Tablebase
    }
}

pub enum ExplorerEvent {
    /// A move chosen from the results.
    Play(String),
}

impl EventEmitter<ExplorerEvent> for PositionExplorer {}

pub struct PositionExplorer {
    layout: Layout,
    fen: String,
    /// The moves from the starting position to `fen`: each continuation is named after its opening.
    moves: Option<Vec<String>>,
    result: Option<PositionLookup>,
    /// The last lookup's failure: with no account it offers Connect Lichess, otherwise Try again.
    failure: Option<CoreError>,
    /// The last lookup was refused while help was held back: made again once it is lent.
    refused: Refused,
    busy: bool,
    epoch: Epoch,
    show_filters: bool,
    accounts: Vec<String>,
    player: Entity<InputState>,
    since: Entity<InputState>,
    /// A game database's player, and which database.
    db_player: Entity<InputState>,
    databases: Entity<SelectState<Vec<Choice>>>,
    /// The databases the select lists, by id and name: an import's progress changes nothing.
    listed: Vec<(String, String)>,
    /// The settings the result shown was looked up with: its heading names their player and
    /// side, and a game database's games open from the database they name.
    looked_up: Prefs,
    /// The variant whose games are looked up; None is standard chess.
    variant: Option<Variant>,
    lookup_task: Option<Task<()>>,
    follow_task: kchess_ui_app::timer::Debounce,
    previews: crate::board::Previews,
    area: Measured,
    /// The game asked for last to guess the moves of, until it opens: replaced, an earlier one
    /// asked for answers to no one. Game A asked for, then game B, once opened B and then A.
    guessing: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl PositionExplorer {
    /// What the explorer follows: the accounts, help lent again, its inputs, the database chosen
    /// and the databases.
    fn subscribe(
        player: &Entity<InputState>,
        since: &Entity<InputState>,
        db_player: &Entity<InputState>,
        databases: &Entity<SelectState<Vec<Choice>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            // Connecting an account answers a lookup that needed one.
            cx.observe(&crate::accounts::handle(cx), |this, accounts, cx| {
                let signed_out = this
                    .failure
                    .as_ref()
                    .is_some_and(|failure| failure.kind == Some(ErrorKind::Login));
                if signed_out && !accounts.read(cx).connected().is_empty() {
                    this.lookup(None, false, None, cx);
                }
            }),
            // Help lent again answers a lookup refused while Lichess was asked for a game in
            // progress: just connected, the lookup went before the check had answered.
            Refused::watch(cx, |this| &mut this.refused, Self::look_again),
            cx.subscribe_in(
                player,
                window,
                |this, state, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        let name = state.read(cx).value().to_string();
                        this.update_prefs(cx, |prefs| prefs.player = name);
                    }
                    InputEvent::PressEnter { .. } => this.lookup(None, true, Some(window), cx),
                    _ => {}
                },
            ),
            cx.subscribe(since, |this, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let since = state.read(cx).value().trim().to_string();
                    this.update_prefs(cx, |prefs| prefs.since = since);
                    this.filters_changed(cx);
                }
            }),
            cx.subscribe_in(
                db_player,
                window,
                |this, state, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        let name = state.read(cx).value().to_string();
                        this.update_prefs(cx, |prefs| prefs.db_player = name);
                        this.filters_changed(cx);
                    }
                    InputEvent::PressEnter { .. } => this.lookup(None, true, Some(window), cx),
                    _ => {}
                },
            ),
            cx.subscribe(
                databases,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(id)) = event {
                        let id = id.to_string();
                        this.update_prefs(cx, |prefs| prefs.database = id);
                        this.result = None;
                        this.lookup(None, false, None, cx);
                    }
                },
            ),
            // An import adds a database, and another window may delete one.
            cx.observe_in(
                &cx.global::<GameDbHandle>().0.clone(),
                window,
                |this, _, window, cx| {
                    this.sync_databases(window, cx);
                    // Its import card draws the import's progress (`render_database`).
                    cx.notify();
                },
            ),
        ]
    }

    pub fn new(layout: Layout, window: &mut Window, cx: &mut Context<Self>) -> PositionExplorer {
        kchess_ui_app::prefs::observe(cx, |prefs| prefs.explorer.clone());
        let prefs = Self::prefs(cx);
        let player = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder_in_language(text::explorer::LICHESS_USERNAME, window, cx)
                .default_value(prefs.player.clone())
        });
        let since = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder_in_language(text::explorer::YYYY_MM, window, cx)
                .default_value(prefs.since.clone())
        });
        let db_player = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder_in_language(text::explorer::PLAYER, window, cx)
                .default_value(prefs.db_player.clone())
        });
        let databases = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let subscriptions = Self::subscribe(&player, &since, &db_player, &databases, window, cx);
        // A database this layout cannot show falls back to Lichess's.
        if !layout.offers(prefs.kind) {
            Self::save_prefs(
                cx,
                Prefs {
                    kind: PositionLookupKind::Opening,
                    ..prefs
                },
            );
        }
        let mut explorer = PositionExplorer {
            layout,
            fen: String::new(),
            moves: None,
            result: None,
            failure: None,
            refused: Refused::default(),
            busy: false,
            epoch: Epoch::default(),
            show_filters: false,
            accounts: Vec::new(),
            player,
            since,
            db_player,
            databases,
            listed: Vec::new(),
            looked_up: Prefs::default(),
            variant: None,
            lookup_task: None,
            follow_task: Default::default(),
            previews: Default::default(),
            area: Measured::default(),
            guessing: None,
            _subscriptions: subscriptions,
        };
        explorer.load_accounts(window, cx);
        explorer.sync_databases(window, cx);
        explorer
    }

    /// The game databases offered: the chosen one while it is there, else the first. One that
    /// arrives while the Database tab waits for it is looked up at once.
    fn sync_databases(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let listed: Vec<(String, String)> = cx
            .global::<GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .map(|database| (database.id.clone(), database.name.clone()))
            .collect();
        if listed == self.listed && !self.listed.is_empty() {
            return;
        }
        let waiting = self.needs_database(cx);
        let chosen = Self::prefs(cx).database;
        let chosen = if listed.iter().any(|(id, _)| *id == chosen) {
            chosen
        } else {
            listed.first().map(|(id, _)| id.clone()).unwrap_or_default()
        };
        let items = listed
            .iter()
            .map(|(id, name)| Choice::new(id.clone(), name.clone()))
            .collect();
        self.listed = listed;
        self.databases
            .update(cx, |select, cx| select.set_items(items, window, cx));
        let value = SharedString::from(chosen.clone());
        self.databases.update(cx, |select, cx| {
            select.set_selected_value(&value, window, cx)
        });
        if Self::prefs(cx).database != chosen {
            self.update_prefs(cx, |prefs| prefs.database = chosen);
        }
        if waiting && !self.needs_database(cx) {
            self.lookup(None, false, None, cx);
        }
        cx.notify();
    }

    /// The Database tab with no database to look up in: it offers an import instead.
    fn needs_database(&self, cx: &App) -> bool {
        let prefs = self.shown_prefs(cx);
        prefs.kind == PositionLookupKind::Database
            && !cx
                .global::<GameDbHandle>()
                .0
                .read(cx)
                .databases(cx)
                .iter()
                .any(|database| database.id == prefs.database)
    }

    /// The name of the game database `id`.
    fn database_name(id: &str, cx: &App) -> Option<String> {
        cx.global::<GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .find(|database| database.id == id)
            .map(|database| database.name.clone())
    }

    fn prefs(cx: &App) -> Prefs {
        kchess_ui_app::prefs::get(cx)
            .explorer
            .clone()
            .unwrap_or_default()
    }

    /// Whether a database can answer for this position.
    fn answers(&self, kind: PositionLookupKind) -> bool {
        answers(kind, self.variant)
    }

    /// The settings as this position uses them: a variant is looked up in Lichess's database
    /// when the chosen one holds standard chess only, and the variant goes with the filters.
    fn shown_prefs(&self, cx: &App) -> Prefs {
        let mut prefs = Self::prefs(cx);
        if !self.answers(prefs.kind) {
            prefs.kind = PositionLookupKind::Opening;
        }
        prefs
    }

    fn options(&self, prefs: &Prefs) -> LookupOptionsFields {
        LookupOptionsFields {
            variant: looked_up_variant(prefs.kind, self.variant),
            ..prefs.options()
        }
    }

    fn save_prefs(cx: &mut App, prefs: Prefs) {
        kchess_ui_app::prefs::set(
            cx,
            kchess_ui_app::prefs::ViewPreference::Explorer(Some(prefs)),
        );
    }

    fn update_prefs(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Prefs)) {
        let mut prefs = Self::prefs(cx);
        change(&mut prefs);
        Self::save_prefs(cx, prefs);
        cx.notify();
    }

    /// The connected accounts, offered as players; the first is the player when none is set.
    fn load_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let data = cx.global::<AppCore>().request(calls::LoadData {});
        // gpui-lints: allow(unguarded_answer) asked once, as the view is built
        cx.spawn_in(window, async move |this, cx| {
            let Some(data) = data.await.warn_on_err() else {
                return;
            };
            let accounts: Vec<String> = data
                .accounts
                .into_iter()
                .filter(|account| account.connected)
                .map(|account| account.username)
                .collect();
            this.update_in(cx, |this, window, cx| {
                if Self::prefs(cx).player.is_empty()
                    && let Some(first) = accounts.first()
                {
                    this.set_player(first.clone(), window, cx);
                }
                this.accounts = accounts;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn set_player(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.player
            .update(cx, |input, cx| input.set_value(name.clone(), window, cx));
        self.update_prefs(cx, |prefs| prefs.player = name);
    }

    fn following(&self, cx: &App) -> bool {
        self.layout.always_follows() || Self::prefs(cx).follow
    }

    fn needs_player(&self, cx: &App) -> bool {
        let prefs = self.shown_prefs(cx);
        prefs.kind == PositionLookupKind::Player && !crate::game::is_username(prefs.player.trim())
    }

    /// Show a position (`opened`: the explorer just came into view). Following moves looks up
    /// another position once the board settles, and the one shown when the explorer opens.
    pub fn show(
        &mut self,
        variant: Variant,
        fen: &str,
        moves: Option<Vec<String>>,
        opened: bool,
        cx: &mut Context<Self>,
    ) {
        let variant = Some(variant).filter(|variant| *variant != Variant::Standard);
        if self.fen == fen && self.moves == moves && self.variant == variant {
            if opened
                && self.following(cx)
                && self.result.is_none()
                && self.failure.is_none()
                && !self.busy
            {
                self.lookup(None, false, None, cx);
            }
            return;
        }
        self.fen = fen.to_string();
        self.moves = moves;
        self.variant = variant;
        self.epoch.invalidate();
        self.result = None;
        self.failure = None;
        self.refused.asking();
        self.busy = false;
        self.lookup_task = None;
        if self.following(cx) {
            self.follow_lookup(cx);
        }
        cx.notify();
    }

    fn follow_lookup(&mut self, cx: &mut Context<Self>) {
        self.follow_task.restart(FOLLOW_DELAY, cx, |this, cx| {
            this.lookup(None, false, None, cx);
        });
    }

    /// The grid follows its position: another filter looks it up again. So does a game
    /// database's answer on the list, which comes from this computer.
    fn filters_changed(&mut self, cx: &mut Context<Self>) {
        let local = self.shown_prefs(cx).kind == PositionLookupKind::Database
            && (self.result.is_some() || self.following(cx));
        if self.layout.always_follows() || local {
            self.follow_lookup(cx);
        }
    }

    /// The chosen database looked up again, as a refused lookup is once help is lent.
    fn look_again(&mut self, cx: &mut Context<Self>) {
        self.lookup(None, false, None, cx);
    }

    /// Look the position up in `kind` (the chosen database when None); `asked` by the user, a
    /// missing player name takes the focus.
    fn lookup(
        &mut self,
        kind: Option<PositionLookupKind>,
        asked: bool,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if let Some(kind) = kind
            && kind != self.shown_prefs(cx).kind
        {
            self.update_prefs(cx, |prefs| prefs.kind = kind);
            self.result = None;
            self.failure = None;
            self.refused.asking();
        }
        if self.needs_player(cx) || self.needs_database(cx) {
            // A lookup still on its way for another database must not land here.
            self.epoch.invalidate();
            self.lookup_task = None;
            self.busy = false;
            self.result = None;
            self.failure = None;
            self.refused.asking();
            if asked
                && self.needs_player(cx)
                && let Some(window) = window
            {
                self.player.update(cx, |input, cx| input.focus(window, cx));
            }
            cx.notify();
            return;
        }
        let request = self.epoch.start();
        let prefs = self.shown_prefs(cx);
        // Replaced by a newer lookup (`lookup_task`), it is dropped, which stops it in the core:
        // a game database's lookup may replay a million games.
        let call = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PositionLookup {
                kind: prefs.kind,
                fen: Fen::new(self.fen.clone())?,
                options: Some(LookupOptions::new(self.options(&prefs))?),
            })
        }));
        self.busy = true;
        self.failure = None;
        self.refused.asking();
        cx.notify();
        let looked_up = prefs;
        self.lookup_task = Some(cx.spawn(async move |this, cx| {
            let outcome = call.await;
            this.update(cx, |this, cx| {
                if !this.epoch.is_current(request) {
                    return;
                }
                this.busy = false;
                this.refused
                    .answered(&outcome, |this| &mut this.refused, Self::look_again, cx);
                match outcome {
                    Ok(data) => {
                        this.result = Some(data);
                        this.looked_up = looked_up;
                        this.prune_previews();
                    }
                    Err(cause) => {
                        crate::log::write(
                            Level::Warn,
                            "position-explorer",
                            &format!("Lookup failed: {}", cause.message),
                        );
                        this.failure = Some(if cause.message.is_empty() {
                            cause.with_message(text::explorer::LOOKUP_FAILED)
                        } else {
                            cause
                        });
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The kind of the result shown.
    fn result_kind(&self) -> Option<PositionLookupKind> {
        self.result.as_ref().map(|result| result.saved.kind)
    }

    /// A listed game's PGN: from the masters' games, the game database it was found in, or
    /// Lichess.
    fn game_pgn(&self, id: &str, cx: &App) -> LocalBoxFuture<'static, Result<String, CoreError>> {
        let core = cx.global::<AppCore>();
        match self.result_kind() {
            Some(PositionLookupKind::Masters) => core
                .lookup(calls::build(|| {
                    Ok(calls::MastersGame {
                        id: GameId::new(id.to_string())?,
                    })
                }))
                .boxed_local(),
            Some(PositionLookupKind::Database) => {
                let database = self.looked_up.database.clone();
                match id.parse::<u64>() {
                    Ok(game) => core
                        .lookup(calls::build(|| {
                            Ok(calls::GameDbGame {
                                database: DatabaseId::new(database)?,
                                game: GameDbGameId::new(game)?,
                            })
                        }))
                        .boxed_local(),
                    Err(_) => futures::future::ready(Err(CoreError::new(
                        text::explorer::THAT_GAME_IS_NOT_LISTED,
                    )))
                    .boxed_local(),
                }
            }
            _ => core
                .lookup(calls::build(|| {
                    Ok(calls::ExportGame {
                        id: GameId::new(id.to_string())?,
                    })
                }))
                .boxed_local(),
        }
    }

    /// Open a listed game on the analysis board, asking first when that would replace unsaved
    /// analysis.
    fn open_game(&mut self, game: ExplorerGame, window: &mut Window, cx: &mut Context<Self>) {
        // Only a Lichess game is known by its id there.
        let lichess = !matches!(
            self.result_kind(),
            Some(PositionLookupKind::Masters | PositionLookupKind::Database)
        );
        let id = game.id.clone();
        let turn = kchess_ui_board::analysis::start_open(cx);
        let call = self.game_pgn(&id, cx);
        let task = cx.spawn_in(window, async move |_, cx| {
            let outcome = call.await;
            cx.update(|window, cx| {
                if !kchess_ui_board::analysis::is_latest_open(turn, cx) {
                    return;
                }
                let pgn = match outcome {
                    Ok(pgn) => pgn,
                    Err(cause) => {
                        kchess_ui_app::notifications::error(
                            Some(text::explorer::COULD_NOT_OPEN_THE_GAME.as_str()),
                            kchess_ui_app::loading::failure("explorer", &cause),
                            window,
                            cx,
                        );
                        return;
                    }
                };
                let origin = GameOrigin {
                    game_id: lichess.then_some(id),
                    white: Some(game.white.clone()),
                    black: Some(game.black.clone()),
                    ..GameOrigin::default()
                };
                kchess_ui_board::analysis::open(
                    Open::Pgn {
                        pgn,
                        opening: Opening {
                            origin: Some(origin),
                            ..Opening::default()
                        },
                        unreadable: true,
                    },
                    window,
                    cx,
                );
            })
            .ok();
        });
        kchess_ui_board::analysis::hold_open(task, cx);
    }

    /// Guess a listed game's moves on Practice, as the side that won (White after a draw).
    fn guess_game(&mut self, game: ExplorerGame, window: &mut Window, cx: &mut Context<Self>) {
        let call = self.game_pgn(&game.id, cx);
        let side = if game.winner == Some(Color::Black) {
            Color::Black
        } else {
            Color::White
        };
        self.guessing = Some(cx.spawn_in(window, async move |_, cx| {
            let outcome = call.await;
            cx.update(|window, cx| match outcome {
                Ok(pgn) => kchess_ui_nav::link::follow(
                    Link::GuessMoves {
                        pgn,
                        side: Some(side),
                    },
                    window,
                    cx,
                ),
                Err(cause) => kchess_ui_app::notifications::error(
                    Some(text::explorer::COULD_NOT_OPEN_THE_GAME.as_str()),
                    kchess_ui_app::loading::failure("explorer", &cause),
                    window,
                    cx,
                ),
            })
            .ok();
        }));
    }

    /// Let go of the boards of positions the result no longer shows: each position stepped
    /// through added a board per move, for as long as the page was open. Called as a result
    /// comes, so drawing only reads which to show.
    fn prune_previews(&mut self) {
        let Some(result) = &self.result else {
            return;
        };
        let fen = &result.saved.fen;
        let shown: std::collections::HashSet<String> = result
            .saved
            .moves
            .iter()
            .map(|entry| {
                let next = next_fen(fen, &entry.uci);
                format!("{next} {}", entry.uci)
            })
            .collect();
        self.previews.retain(|key| shown.contains(key));
    }

    fn preview(&mut self, fen: &str, uci: &str, cx: &mut Context<Self>) -> Entity<ChessBoard> {
        let variant = self.variant.unwrap_or_default();
        self.previews.board(
            format!("{fen} {uci}"),
            || BoardState::preview(fen, variant, Color::White, Some(uci)),
            cx,
        )
    }

    /// The result's heading, naming what it was looked up for: a player's name and side typed
    /// since are not yet looked up.
    fn heading(&self, result: &PositionLookup, cx: &App) -> String {
        let saved = &result.saved;
        let prefs = &self.looked_up;
        if let Some(opening) = &saved.opening
            && self.layout == Layout::List
        {
            return opening.clone();
        }
        match saved.kind {
            PositionLookupKind::Tablebase => {
                text::explorer::tablebase_for_the_side_to_move(category(saved.category, false))
            }
            PositionLookupKind::Masters => text::explorer::MASTER_GAMES_OVER_THE_BOARD.into(),
            PositionLookupKind::Player => {
                text::explorer::games_of_as(&prefs.player, text::side_named(prefs.color).as_str())
            }
            PositionLookupKind::Opening => text::explorer::LICHESS_GAMES.into(),
            PositionLookupKind::Database => {
                let name = Self::database_name(&prefs.database, cx);
                database_heading(name, &prefs.db_player)
            }
        }
    }
}

/// The position `uci` reaches from `fen`; `fen` itself when the move is not legal there.
fn next_fen(fen: &str, uci: &str) -> String {
    kchess_domain::replay::replay_positions(fen, &[uci.to_string()])
        .get(1)
        .map_or_else(|| fen.to_string(), |position| position.fen.clone())
}

#[cfg(test)]
mod tests;
