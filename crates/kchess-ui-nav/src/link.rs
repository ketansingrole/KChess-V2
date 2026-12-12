use gpui_kit::{App, Window};
use kchess_contracts::types::{
    GameDbStructure, InsightsQueryFields, LichessGame, MissedTactic, OpeningChoice, Puzzle,
    TournamentSystem,
};
use kchess_domain::variant::Setup;
use shakmaty::Color;

use crate::page::Page;

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    PlayedGame(String),
    LichessGames,
    LichessAccount(String),
    LichessGame(Box<LichessGame>),
    Mistakes,
    MissedEndgames,
    TrainStudy(String),
    ReviewStudy {
        study: String,
        color: Color,
    },
    TrainOpening(OpeningChoice),
    PractiseTactic {
        query: InsightsQueryFields,
        tactic: MissedTactic,
    },
    YourEndgames(Vec<String>),
    GuessMoves {
        pgn: String,
        side: Option<Color>,
    },
    ReviewPuzzles(Vec<Puzzle>),
    OpeningPuzzles(String),
    EditPosition {
        setup: Setup,
        orientation: Color,
    },
    GamesAt(String),
    GamesWithStructure {
        database: String,
        player: String,
        structure: GameDbStructure,
    },
    ManageDatabases,
    PlayComputerFrom(Setup),
    PlayFriendFrom(Setup),
    Challenge(String),
    ChallengePlayer(String),
    OnlineGame(String),
    WatchPlayer(String),
    WatchGame(String),
    Tournament {
        system: TournamentSystem,
        id: String,
    },
    TournamentById(String),
    DownloadStockfish,
}

impl Link {
    pub fn guess_moves_as_winner(pgn: String, winner: Option<Color>) -> Link {
        Link::GuessMoves {
            pgn,
            side: Some(winner.unwrap_or(Color::White)),
        }
    }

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

pub fn follow(link: Link, window: &mut Window, cx: &mut App) {
    if let Some(shell) = crate::shell::current_shell(cx) {
        shell.follow(link, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_guessed_as_its_winner_and_as_white_after_a_draw() {
        let side = |winner| match Link::guess_moves_as_winner(String::new(), winner) {
            Link::GuessMoves { side, .. } => side,
            _ => None,
        };
        assert_eq!(side(Some(Color::Black)), Some(Color::Black));
        assert_eq!(side(Some(Color::White)), Some(Color::White));
        assert_eq!(side(None), Some(Color::White));
    }
}
