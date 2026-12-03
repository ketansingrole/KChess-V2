//! The endgames of Your games that slipped away (`gameDbYourEndgames`): each of your games is
//! replayed, and at each of your moves from a position with five pieces or fewer the endgame
//! tablebases judge the position before it and after it. A win that became a draw or a loss, or
//! a draw that became a loss, is listed: the first in a game, since what follows it comes of it.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::Connection;
use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::variant::VariantPosition;
use shakmaty::{Chess, Color, EnPassantMode, Move, Position as _, Role};
use shakmaty_syzygy::Tablebase;

use super::search;
use crate::store::sql::Sql as _;
use crate::tablebase::slips::{self, Slip, material};
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::YourEndgame;
use kchess_domain::gamedb;

/// The most endgames an answer lists.
pub const MOST: usize = 200;

/// The slip as Your endgames lists it, of `game` against `opponent` on `date`.
fn endgame(
    slip: Slip,
    game: String,
    you: Color,
    opponent: String,
    date: Option<String>,
) -> YourEndgame {
    YourEndgame {
        game,
        fen: slip.fen(),
        side: if you == Color::White {
            "white"
        } else {
            "black"
        }
        .into(),
        goal: slip.goal.into(),
        san: SanPlus::from_move_and_play_unchecked(&mut slip.pos.clone(), slip.played).to_string(),
        became: slip.became.into(),
        material: material(&slip.pos, you),
        number: slip.pos.fullmoves().get(),
        opponent,
        date,
    }
}

/// The games of Your games (`db`) where one of `names` (in any case) played, the newest first,
/// each replayed for the first of their moves that gave away a win or a draw in `tables`. Answers
/// the games gone through and at most `MOST` such moves.
pub fn your_endgames(
    db: &Connection,
    names: &[String],
    tables: &Tablebase<Chess>,
    stop: &AtomicBool,
) -> Result<(u64, Vec<YourEndgame>)> {
    let names: HashSet<String> = names
        .iter()
        .map(|name| name.trim().to_lowercase())
        .collect();
    let mut statement = db
        .prepare(
            "SELECT g.id, w.name, b.name, g.fen, g.moves, g.date FROM games g
             JOIN players w ON w.id = g.white JOIN players b ON b.id = g.black
             WHERE g.import_id <= ?1 ORDER BY g.date_key DESC, g.id DESC",
        )
        .sql()?;
    let mut rows = statement.query([search::visible(db)?]).sql()?;
    let (mut games, mut found) = (0, Vec::new());
    while let Some(row) = rows.next().sql()? {
        if stop.load(Ordering::Relaxed) {
            return Err(CoreError::new("Looking through your endgames stopped."));
        }
        let (white, black): (String, String) = (row.get(1).sql()?, row.get(2).sql()?);
        let (you, opponent) = if names.contains(&white.trim().to_lowercase()) {
            (Color::White, black)
        } else if names.contains(&black.trim().to_lowercase()) {
            (Color::Black, white)
        } else {
            continue;
        };
        games += 1;
        let fen: Option<String> = row.get(3).sql()?;
        let code: Vec<u8> = row.get(4).sql()?;
        let Some((start, moves)) = gamedb::start_of(fen.as_deref())
            .and_then(|start| Some((start.clone(), gamedb::decode_line(&start, &code)?)))
        else {
            continue;
        };
        let VariantPosition::Chess(pos) = start else {
            continue;
        };
        let id: i64 = row.get(0).sql()?;
        if let Some(slip) = slips::scan(pos, &moves, you, tables)?.slip {
            found.push(endgame(
                slip,
                id.to_string(),
                you,
                opponent,
                row.get(5).sql()?,
            ));
        }
        if found.len() >= MOST {
            break;
        }
    }
    Ok((games, found))
}
