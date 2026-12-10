//! Play with computer: a game against
//! Stockfish at a chosen level. The rules run the game (`game::computer`); this page answers their
//! reads, runs the engine searches the game asks for, keeps the clocks moving and saves the
//! unfinished game in the profile, to resume it. Another page sends a position to play from as a
//! link (`kchess_ui_nav::link::Link::PlayComputerFrom`), and Review game opens the analysis board
//! (`kchess_ui_board::analysis`), neither naming the other's crate.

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

// The app's services, the design system and the board, under the names this page's modules use.
use kchess_ui::theme;
use kchess_ui_app::{loading, log, played, settings, timer};
use kchess_ui_board::{board, export, game, notation, sound, widgets};
use kchess_ui_data::game_db;
use kchess_ui_nav::play_layout;

use kchess_contracts::calls;
use kchess_contracts::check::{Bounded, Fen, Moves};
use kchess_contracts::types::{
    EngineLevel, LookupOptions, PositionLookup, PositionLookupKind, Speed,
};
use kchess_domain::games::archive::Snapshot;
use kchess_domain::training::clock::format_clock;
use kchess_domain::variant::{Setup, Variant};
use kchess_ui_app::log::ResultExt as _;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView;
use std::time::Instant;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Redo, Undo};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, IndexPath, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::types::{HistoryKind, SessionDocument, SessionKind, Sessions};
use kchess_domain::color::ColorChoice;
use kchess_domain::games::archive::Identity;
use kchess_domain::training::engine_levels;
use kchess_ui::direction::h_flex;
use shakmaty::Color;

use crate::board::{BoardEvent, ChessBoard};
use crate::export::Exporter;
use crate::game::history::HistoryPlace;
use crate::game::played::PlayedGame;
use crate::game::session::{Resumes, SessionSaver};
use crate::game::surface::{self, Faces, MoveBox, Steps};
use crate::game::view;
use crate::play_layout::{PANEL_MAX, PANEL_MIN, PANEL_ZEN, PlayLayout};
use crate::played::PlayedHandle;
use crate::settings::SettingsHandle;
use crate::theme::{Palette, radii};
use kchess_domain::games::Host;
use kchess_domain::games::computer::{
    self, ComputerGame, Effect, Opponent, SearchRequest, Sparring,
};
use kchess_domain::games::human;
use kchess_ui::icon;
use kchess_ui_app::core::AppCore;
use options::{Chosen, Current, GameOptions};
use widgets::{Side, Tone};

mod actions;
mod draw;
mod options;
mod page;
mod record;
mod search;
mod state;
#[cfg(test)]
mod tests;
mod voice;

/// The engine as last checked.
#[derive(Clone, Copy, PartialEq)]
enum Engine {
    Checking,
    Ready,
    Missing,
}

/// Work a spoken command leaves for after the phrase is read.
type Deferred = Box<dyn FnOnce(&mut ComputerPage, &mut Window, &mut Context<ComputerPage>)>;

/// The game's actions Quick Pick offers on this page.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    TakeBack,
    Redo,
    Resign,
    NewGame,
    SwitchSides,
    Flip,
    CopyPgn,
    Review,
}

/// A question the page asks before it throws a game away.
#[derive(Clone, Copy, PartialEq)]
enum Question {
    NewGame,
    Resign,
    SwitchSides,
    /// A new game with the options the player chose.
    Options,
}

pub struct ComputerPage {
    game: ComputerGame,
    /// The game's end, sounded as it happens.
    end_sound: crate::sound::EndSound,
    board: Entity<ChessBoard>,
    exporter: Entity<Exporter>,
    level: Entity<SelectState<Vec<SharedString>>>,
    /// The level ids in the order `level` lists them.
    levels: Vec<EngineLevel>,
    moves: MoveBox,
    started: Instant,
    engine: Engine,
    /// The engine checks: each new game checks for its variant's engine, and the core answers
    /// them in any order, so only the latest check's answer counts. A restored Atomic game's
    /// check answered after a new Standard game's showed its engine missing.
    engine_checks: crate::loading::Epoch,
    /// No live Lichess game blocks the engine.
    allowed: bool,
    /// The unfinished game the profile keeps, read to resume it and saved as it changes.
    saver: SessionSaver<ComputerPage>,
    search: Option<Task<()>>,
    /// The move count at which the opening moves ran out (the imitated player's games had no
    /// move, or people's games were too few): from there on the search plays, until a takeback
    /// goes back before it. 0 when the explorer failed: then for the whole game.
    out_of_games: Option<usize>,
    ticker: Option<Task<()>>,
    /// The player's low-time warning; the computer's clock runs low unannounced.
    low_time: crate::game::low_time::LowTime,
    faces: Faces<[Option<SharedString>; 2]>,
    error: Option<kchess_contracts::said::Said>,
    /// A failed search was searched again once, after the engine check: a second failure in a
    /// row stops there instead of searching on.
    retried: bool,
    /// The engine reported ready, yet its searches kept failing: the computer waits for Try
    /// again (or the player's next action) rather than searching again and again.
    stalled: bool,
    /// Options waiting for the player to confirm throwing away the game in progress.
    pending: Option<Chosen>,
    /// The game's place in Game history, once the saved game has been read.
    history: Option<HistoryPlace>,
    /// Spoken moves and commands, and the question voice can answer.
    voice: kchess_ui_board::voice::moves::VoiceMoves,
    asked: Option<Question>,
    /// The board turned (F) to face the computer's side.
    flipped: bool,
    layout: PlayLayout,
    focus: FocusHandle,
    wheel: view::Wheel,
    _subscriptions: Vec<Subscription>,
}

/// Play Stockfish at a level and side, from Quick Pick.
pub fn play_level(level: EngineLevel, color: ColorChoice, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::show::<ComputerPage>(window, cx, move |page, window, cx| {
        page.play_level(level, color, window, cx)
    });
}
