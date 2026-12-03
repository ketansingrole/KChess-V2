//! What pasted or dropped text is: a Lichess link (a study chapter, a broadcast, a TV channel, a
//! tournament, a profile, a FIDE player, a puzzle, a puzzle race, a challenge, a game), a
//! Chess.com game link, numbered moves or a position. Paste, Quick Pick and the analysis board's
//! import read it here, so they agree on what each one is; the app says what each can open.

use crate::game::{BroadcastLink, GameLink};

/// Something pasted that KChess can open.
pub enum Pasted {
    StudyChapter {
        study: String,
        chapter: String,
    },
    Broadcast(BroadcastLink),
    Tv(String),
    Tournament {
        system: &'static str,
        id: String,
    },
    Profile(String),
    /// A FIDE player, by their FIDE id.
    FidePlayer(u64),
    Puzzle(String),
    /// A Lichess puzzle race, by its id.
    Racer(String),
    /// A Lichess challenge, by its id: a game link's colour link.
    Challenge(String),
    Game(GameLink),
    /// A Chess.com game, by the id its synced game is kept under (`cc-l123`).
    ChesscomGame(String),
    /// Numbered moves, with or without PGN headers, the analysis board can play.
    Moves(String),
    /// A legal position's FEN.
    Position(String),
}

/// What `text` is, tried in this order: a Lichess link (a study chapter, a broadcast, a TV
/// channel, a tournament, a profile, a FIDE player, a puzzle, a puzzle race, a challenge, a
/// game), a Chess.com game link, numbered moves,
/// then a FEN.
pub fn classify(text: &str) -> Option<Pasted> {
    if let Some((study, chapter)) = crate::game::study_link(text) {
        return Some(Pasted::StudyChapter { study, chapter });
    }
    if let Some(link) = crate::game::broadcast_link(text) {
        return Some(Pasted::Broadcast(link));
    }
    if let Some(channel) = kchess_domain::links::tv_link(text) {
        return Some(Pasted::Tv(channel));
    }
    if let Some((system, id)) = kchess_domain::links::tournament_link(text) {
        return Some(Pasted::Tournament { system, id });
    }
    if let Some(name) = crate::game::profile_link(text) {
        return Some(Pasted::Profile(name));
    }
    if let Some(id) = kchess_domain::links::fide_link(text) {
        return Some(Pasted::FidePlayer(id));
    }
    if let Some(id) = kchess_domain::links::training_link(text) {
        return Some(Pasted::Puzzle(id));
    }
    if let Some(id) = kchess_domain::links::racer_link(text) {
        return Some(Pasted::Racer(id));
    }
    if let Some(id) = kchess_domain::links::challenge_link(text) {
        return Some(Pasted::Challenge(id));
    }
    if let Some(link) = crate::game::game_link(text) {
        return Some(Pasted::Game(link));
    }
    if let Some(id) = kchess_domain::chesscom::pasted_game_link(text) {
        return Some(Pasted::ChesscomGame(id));
    }
    if let Some(pgn) = movetext(text) {
        return Some(Pasted::Moves(pgn));
    }
    text.contains('/')
        .then(|| kchess_domain::editor::EditorSetup::from_fen(text))
        .flatten()
        .map(|setup| setup.fen())
        .filter(|fen| crate::game::position_problem(fen).is_none())
        .map(Pasted::Position)
}

/// Numbered moves (`1. e4 e5 2. Nf3`, with or without PGN headers) the analysis board can play.
fn movetext(text: &str) -> Option<String> {
    let numbered = text.split_whitespace().any(|word| word.starts_with("1."));
    (numbered && crate::game::pgn_analysable(text))
        .then(|| crate::game::tree::TreeNode::from_pgn(text))
        .flatten()
        .filter(|tree| !tree.children.is_empty())
        .map(|_| text.to_string())
}

#[cfg(test)]
mod tests {
    use super::{Pasted, classify};

    /// Each kind of text is read as what it is, a study's link before a game's.
    #[test]
    fn pasted_text_is_read_as_what_it_is() {
        let kind = |text: &str| match classify(text) {
            Some(Pasted::StudyChapter { .. }) => "study",
            Some(Pasted::Broadcast(_)) => "broadcast",
            Some(Pasted::Tv(_)) => "tv",
            Some(Pasted::Tournament { .. }) => "tournament",
            Some(Pasted::Profile(_)) => "profile",
            Some(Pasted::FidePlayer(_)) => "fide player",
            Some(Pasted::Puzzle(_)) => "puzzle",
            Some(Pasted::Racer(_)) => "racer",
            Some(Pasted::Challenge(_)) => "challenge",
            Some(Pasted::Game(_)) => "game",
            Some(Pasted::ChesscomGame(_)) => "chesscom game",
            Some(Pasted::Moves(_)) => "moves",
            Some(Pasted::Position(_)) => "position",
            None => "nothing",
        };
        assert_eq!(kind("https://lichess.org/study/abcdEFGH/ijklMNOP"), "study");
        assert_eq!(kind("https://lichess.org/@/someone"), "profile");
        assert_eq!(
            kind("https://lichess.org/fide/35009192/Erigaisi_Arjun"),
            "fide player"
        );
        assert_eq!(kind("https://lichess.org/tv/blitz"), "tv");
        assert_eq!(kind("https://lichess.org/abcdEFGH"), "game");
        assert_eq!(kind("https://lichess.org/racer/nkEw7"), "racer");
        assert_eq!(
            kind("https://lichess.org/abcdEFGH?color=black"),
            "challenge"
        );
        assert_eq!(
            kind("https://www.chess.com/game/live/104785391234"),
            "chesscom game"
        );
        assert_eq!(kind("1. e4 e5 2. Nf3"), "moves");
        assert_eq!(
            kind("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"),
            "position"
        );
        assert_eq!(kind("hello"), "nothing");
    }
}
