//! One page asking another to show something: a played game in Game history, the mistakes on
//! Practice, the puzzles missed. A page names what it wants as a `Link` and `follow`s it; the
//! page that shows it answers (`PageView::follow`). Neither names the other's crate, so a page
//! crate never depends on another page crate to link into it, and each builds on its own.

use gpui_kit::{App, Window};
use kchess_contracts::types::{LichessGame, Puzzle};
use shakmaty::Color;

use crate::page::Page;

/// What one page asks another to show.
#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    /// Game history at a played game, by its id (Home's recent games).
    PlayedGame(String),
    /// Game history's Lichess tab.
    LichessGames,
    /// Game history's Lichess tab at an account's synced games.
    LichessAccount(String),
    /// A synced Lichess game in Game history.
    LichessGame(Box<LichessGame>),
    /// Practice → Mistakes.
    Mistakes,
    /// Practice → Endgames at the drills missed that are due again.
    MissedEndgames,
    /// Practice → Openings on a study's repertoire.
    TrainStudy(String),
    /// Practice → Openings on a study's lines for a side, its due lines first.
    ReviewStudy { study: String, color: Color },
    /// Guess the move through a game's PGN as a side (the winner's by default), on Practice.
    GuessMoves { pgn: String, side: Option<Color> },
    /// The missed puzzles that are due again, on Puzzles.
    ReviewPuzzles(Vec<Puzzle>),
}

impl Link {
    /// The page that shows it.
    pub fn page(&self) -> Page {
        match self {
            Link::PlayedGame(_)
            | Link::LichessGames
            | Link::LichessAccount(_)
            | Link::LichessGame(_) => Page::History,
            Link::Mistakes
            | Link::MissedEndgames
            | Link::TrainStudy(_)
            | Link::ReviewStudy { .. }
            | Link::GuessMoves { .. } => Page::Practice,
            Link::ReviewPuzzles(_) => Page::Puzzles,
        }
    }
}

/// Open the page `link` names as the sidebar would, then have it show what `link` asks.
pub fn follow(link: Link, window: &mut Window, cx: &mut App) {
    if let Some(shell) = crate::shell::current_shell(cx) {
        shell.follow(link, window, cx);
    }
}
