//! One page asking another to show something: a played game in Game history, the mistakes on
//! Practice, the puzzles missed. A page names what it wants as a `Link` and `follow`s it; the
//! page that shows it answers (`PageView::follow`). Neither names the other's crate, so a page
//! crate never depends on another page crate to link into it, and each builds on its own.

use gpui_kit::{App, Window};
use kchess_contracts::types::{
    GameDbStructure, InsightsQuery, LichessGame, MissedTactic, OpeningChoice, Puzzle,
    TournamentSystem,
};
use kchess_domain::variant::Setup;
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
    ReviewStudy {
        study: String,
        color: Color,
    },
    /// Practice → Openings on an opening's line (Openings' Train).
    TrainOpening(OpeningChoice),
    /// Practice → Your mistakes on the drills of one kind of tactic from an Insights filter's
    /// reviewed games.
    PractiseTactic {
        query: InsightsQuery,
        tactic: MissedTactic,
    },
    /// Practice → Endgames → Your endgames, on these positions (FEN) of them.
    YourEndgames(Vec<String>),
    /// Guess the move through a game's PGN as a side (the winner's by default), on Practice.
    GuessMoves {
        pgn: String,
        side: Option<Color>,
    },
    /// The missed puzzles that are due again, on Puzzles.
    ReviewPuzzles(Vec<Puzzle>),
    /// Puzzles from one opening, by its name (Openings' Train with puzzles).
    OpeningPuzzles(String),
    /// The board editor on a setup's position, facing `orientation`.
    EditPosition {
        setup: Setup,
        orientation: Color,
    },
    /// The Database page listing the games that reached a FEN's position.
    GamesAt(String),
    /// The Database page listing a database's games of a player that reach a pawn structure.
    GamesWithStructure {
        database: String,
        player: String,
        structure: GameDbStructure,
    },
    /// The Database page with its databases listed to manage (Settings → Storage's Manage).
    ManageDatabases,
    /// A game against Stockfish (Fairy-Stockfish in another variant) from a setup's position,
    /// as the side to move; a position that cannot be played only opens the page.
    PlayComputerFrom(Setup),
    /// A game over the board from a setup's position; one that cannot be played only opens the
    /// page.
    PlayFriendFrom(Setup),
    /// A Lichess challenge by its id, on Play on Lichess, to accept or decline.
    Challenge(String),
    /// Play on Lichess's form, to challenge a Lichess player by name to a casual game.
    ChallengePlayer(String),
    /// A live Lichess game of the active account's, by its id, on Play on Lichess (a
    /// tournament's or a bulk pairing's).
    OnlineGame(String),
    /// Watch, on the game a Lichess player by name is playing.
    WatchPlayer(String),
    /// Watch, on a game being played on Lichess, by its id (a tournament's top game).
    WatchGame(String),
    /// A Lichess tournament on Tournaments, by its system (arena or Swiss) and its id.
    Tournament {
        system: TournamentSystem,
        id: String,
    },
    /// A Lichess tournament on Tournaments known only by its id (a game's): a Swiss event if
    /// KChess knows it as one, else an arena.
    TournamentById(String),
    DownloadStockfish,
}

impl Link {
    /// The page that shows it.
    pub(crate) fn page(&self) -> Page {
        match self {
            Link::PlayedGame(_)
            | Link::LichessGames
            | Link::LichessAccount(_)
            | Link::LichessGame(_) => Page::History,
            Link::Mistakes
            | Link::MissedEndgames
            | Link::TrainStudy(_)
            | Link::ReviewStudy { .. }
            | Link::TrainOpening(_)
            | Link::PractiseTactic { .. }
            | Link::YourEndgames(_)
            | Link::GuessMoves { .. } => Page::Practice,
            Link::ReviewPuzzles(_) | Link::OpeningPuzzles(_) => Page::Puzzles,
            Link::EditPosition { .. } => Page::Editor,
            Link::GamesAt(_) | Link::GamesWithStructure { .. } | Link::ManageDatabases => {
                Page::Database
            }
            Link::PlayComputerFrom(_) => Page::Computer,
            Link::PlayFriendFrom(_) => Page::Local,
            Link::Challenge(_) | Link::ChallengePlayer(_) | Link::OnlineGame(_) => Page::Online,
            Link::WatchPlayer(_) | Link::WatchGame(_) => Page::Watch,
            Link::Tournament { .. } | Link::TournamentById(_) => Page::Tournaments,
            Link::DownloadStockfish => Page::Settings,
        }
    }
}

/// Open the page `link` names as the sidebar would, then have it show what `link` asks.
pub fn follow(link: Link, window: &mut Window, cx: &mut App) {
    if let Some(shell) = crate::shell::current_shell(cx) {
        shell.follow(link, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::Link;
    use crate::page::Page;
    use kchess_domain::variant::{Setup, Variant};
    use shakmaty::Color;

    /// Each link opens the page that shows it: the analysis board's links into the editor, the
    /// Database page, the Computer page, Over the board and Play on Lichess; Openings' into
    /// Practice and Puzzles.
    #[test]
    fn each_link_names_the_page_that_shows_it() {
        let setup = Setup {
            variant: Variant::Standard,
            fen: "8/8/8/8/8/8/8/K6k w - - 0 1".into(),
        };
        for (link, page) in [
            (
                Link::EditPosition {
                    setup: setup.clone(),
                    orientation: Color::Black,
                },
                Page::Editor,
            ),
            (Link::GamesAt(setup.fen.clone()), Page::Database),
            (Link::ManageDatabases, Page::Database),
            (Link::PlayComputerFrom(setup.clone()), Page::Computer),
            (Link::PlayFriendFrom(setup), Page::Local),
            (Link::Challenge("abcdEFGH".into()), Page::Online),
            (Link::ChallengePlayer("alice".into()), Page::Online),
            (Link::WatchPlayer("alice".into()), Page::Watch),
            (Link::OnlineGame("abcdEFGH".into()), Page::Online),
            (Link::WatchGame("abcdEFGH".into()), Page::Watch),
            (Link::Mistakes, Page::Practice),
            (
                Link::Tournament {
                    system: kchess_contracts::types::TournamentSystem::Swiss,
                    id: "abcdEFGH".into(),
                },
                Page::Tournaments,
            ),
            (Link::TournamentById("abcdEFGH".into()), Page::Tournaments),
            (Link::YourEndgames(Vec::new()), Page::Practice),
            (
                Link::TrainOpening(kchess_contracts::types::OpeningChoice {
                    name: "Sicilian Defense".into(),
                    moves: vec!["e2e4".into(), "c7c5".into()],
                }),
                Page::Practice,
            ),
            (
                Link::OpeningPuzzles("Sicilian Defense".into()),
                Page::Puzzles,
            ),
            (
                Link::GamesWithStructure {
                    database: "own".into(),
                    player: "alice".into(),
                    structure: kchess_contracts::types::GameDbStructure::Stonewall,
                },
                Page::Database,
            ),
            (Link::DownloadStockfish, Page::Settings),
        ] {
            assert_eq!(link.page(), page, "{link:?}");
        }
    }
}
