//! Chess.com players whose games are synced. Their games live
//! in `games` like Lichess games, under the account `name@chess.com`
//! (`kchess_domain::chesscom::account_of`), so History, reviews, insights and drills read them
//! unchanged. Each monthly archive's validators (`ETag`, `Last-Modified`) are kept so an unchanged
//! month is not downloaded again, and a month that ended and was read in full is not asked again.

use rusqlite::{Connection, OptionalExtension, params};

use super::games::{GameRows, purge_account_data, trim_games};
use super::sql::{Sql as _, transaction};
use crate::time::now_ms;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{ChesscomAccount, LichessGame};
use kchess_domain::chesscom::account_of;

/// What was last read of one month's archive.
#[derive(Debug, Clone, PartialEq)]
pub struct Archive {
    pub month: String,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MonthArchive {
    pub username: String,
    pub read: Archive,
    pub games: Vec<LichessGame>,
}

pub fn accounts(db: &Connection) -> Result<Vec<ChesscomAccount>> {
    let mut statement = db
        .prepare("SELECT username, addedAt, lastSyncedAt FROM chesscom_accounts ORDER BY addedAt, username")
        .sql()?;
    statement
        .query_map([], |row| {
            Ok(ChesscomAccount {
                username: row.get(0)?,
                added_at: row.get(1)?,
                last_synced_at: row.get(2)?,
            })
        })
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()
}

/// The player as they were added (their spelling), or why they are not there.
fn stored(db: &Connection, username: &str) -> Result<String> {
    db.query_row(
        "SELECT username FROM chesscom_accounts WHERE username = ? COLLATE NOCASE",
        [username],
        |row| row.get(0),
    )
    .optional()
    .sql()?
    .ok_or_else(|| CoreError::new(kchess_contracts::said::THIS_ACCOUNT_WAS_REMOVED_DURING_SYNC))
}

/// Adds a player; one already added keeps its games, sync state and spelling.
pub fn add_account(db: &Connection, username: &str) -> Result<Vec<ChesscomAccount>> {
    db.execute(
        "INSERT OR IGNORE INTO chesscom_accounts (username, addedAt) VALUES (?, ?)",
        params![username, now_ms()],
    )
    .sql()?;
    accounts(db)
}

/// Removes a player with their games, the reviews only those games used, and their archives.
pub fn remove_account(db: &Connection, username: &str) -> Result<Vec<ChesscomAccount>> {
    transaction(db, || {
        let name = stored(db, username).unwrap_or_else(|_| username.to_owned());
        purge_account_data(db, &account_of(&name), false).sql()?;
        db.execute(
            "DELETE FROM chesscom_accounts WHERE username = ? COLLATE NOCASE",
            [username],
        )
        .sql()?;
        Ok(())
    })?;
    accounts(db)
}

/// What was last read of each month's archive of a player.
pub fn archives(db: &Connection, username: &str) -> Result<Vec<Archive>> {
    let mut statement = db
        .prepare(
            "SELECT month, etag, lastModified, complete FROM chesscom_archives WHERE username = ? COLLATE NOCASE ORDER BY month",
        )
        .sql()?;
    statement
        .query_map([username], |row| {
            Ok(Archive {
                month: row.get(0)?,
                etag: row.get(1)?,
                last_modified: row.get(2)?,
                complete: row.get::<_, i64>(3)? != 0,
            })
        })
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()
}

/// One month's games and its validators, in one transaction: a month is never marked read
/// without its games.
pub fn save_archive(db: &Connection, archive: &MonthArchive) -> Result<()> {
    let MonthArchive {
        username,
        read,
        games,
    } = archive;
    transaction(db, || {
        let account = account_of(&stored(db, username)?);
        let mut rows = GameRows::new(db)?;
        for game in games {
            // The row's account is the stored player's, whatever case the archive spelled it in.
            rows.write_game(game, &account)?;
        }
        db.execute(
            "INSERT INTO chesscom_archives (username, month, etag, lastModified, complete) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(username, month) DO UPDATE SET etag = excluded.etag,
               lastModified = excluded.lastModified, complete = excluded.complete",
            params![
                username,
                read.month,
                read.etag,
                read.last_modified,
                read.complete,
            ],
        )
        .sql()?;
        Ok(())
    })
}

/// The end of a sync: the player keeps their newest `MAX_GAMES` games, and the sync time.
pub fn finish_sync(db: &Connection, username: &str, synced_at: i64) -> Result<()> {
    transaction(db, || {
        let account = account_of(&stored(db, username)?);
        trim_games(db, &account)?;
        db.execute(
            "UPDATE chesscom_accounts SET lastSyncedAt = ? WHERE username = ? COLLATE NOCASE",
            params![synced_at, username],
        )
        .sql()?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::games::MAX_GAMES;
    use kchess_domain::color::Color;
    use kchess_domain::perf::{Perf, Speed};
    use kchess_domain::records::games::GameStatus;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        super::super::migrations::migrate(&db).unwrap();
        db
    }

    fn game(id: &str, created_at: i64) -> LichessGame {
        LichessGame {
            id: id.into(),
            account: "ignored".into(),
            created_at,
            last_move_at: created_at,
            rated: true,
            speed: Speed::Blitz.into(),
            perf: Perf::Speed(Speed::Blitz).into(),
            status: GameStatus::Resign.into(),
            winner: Some(Color::White),
            color: Color::White,
            opponent: "bob".into(),
            opponent_rating: Some(1400),
            player_rating: Some(1500),
            rating_diff: None,
            opening: None,
            moves: "e4 e5".into(),
            pgn: Some("1. e4 e5 1-0".into()),
        }
    }

    fn month(
        username: &str,
        etag: Option<&str>,
        complete: bool,
        games: Vec<LichessGame>,
    ) -> MonthArchive {
        MonthArchive {
            username: username.into(),
            read: Archive {
                month: "2024/03".into(),
                etag: etag.map(str::to_owned),
                last_modified: None,
                complete,
            },
            games,
        }
    }

    fn count(db: &Connection, account: &str) -> i64 {
        db.query_row(
            "SELECT COUNT(*) FROM games WHERE account = ?",
            [account],
            |row| row.get(0),
        )
        .unwrap()
    }

    #[test]
    fn a_month_is_saved_with_its_games_and_removing_the_player_clears_them() {
        let db = database();
        add_account(&db, "Alice").unwrap();
        add_account(&db, "alice").unwrap();
        assert_eq!(accounts(&db).unwrap().len(), 1);
        // The Lichess player of the same name keeps their games.
        db.execute(
            "INSERT INTO accounts (username, connected) VALUES ('alice', 0)",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO games (account, id, createdAt, lastMoveAt, rated, speed, perf, status, color, opponent, moves) VALUES ('alice', 'abcdefgh', 1, 1, 1, 'blitz', 'blitz', 'mate', 'white', 'x', 'e4')",
            [],
        )
        .unwrap();
        let archive = month(
            "ALICE",
            Some("\"v1\""),
            true,
            vec![game("cc-l1", 10), game("cc-l2", 20)],
        );
        save_archive(&db, &archive).unwrap();
        assert_eq!(count(&db, "Alice@chess.com"), 2);
        assert_eq!(
            archives(&db, "alice").unwrap(),
            std::slice::from_ref(&archive.read)
        );
        assert_eq!(
            super::super::games::synced_game(&db, "cc-l2").unwrap(),
            Some(LichessGame {
                account: "Alice@chess.com".into(),
                ..game("cc-l2", 20)
            })
        );
        remove_account(&db, "alice").unwrap();
        assert_eq!(count(&db, "Alice@chess.com"), 0);
        assert_eq!(count(&db, "alice"), 1);
        assert_eq!(archives(&db, "alice").unwrap(), []);
    }

    #[test]
    fn a_removed_player_takes_no_more_games() {
        let db = database();
        let archive = month("carol", None, true, vec![game("cc-l1", 10)]);
        let error = save_archive(&db, &archive).unwrap_err();
        assert!(error.message.contains("removed"), "{}", error.message);
        assert_eq!(count(&db, "carol@chess.com"), 0);
        assert!(finish_sync(&db, "carol", 5).is_err());
    }

    #[test]
    fn a_sync_keeps_the_newest_games() {
        let db = database();
        add_account(&db, "dave").unwrap();
        let games: Vec<LichessGame> = (0..(MAX_GAMES + 3))
            .map(|n| game(&format!("cc-l{n}"), n))
            .collect();
        let archive = month("dave", None, false, games);
        save_archive(&db, &archive).unwrap();
        finish_sync(&db, "dave", 99).unwrap();
        assert_eq!(count(&db, "dave@chess.com"), MAX_GAMES);
        let oldest: i64 = db
            .query_row(
                "SELECT MIN(createdAt) FROM games WHERE account = 'dave@chess.com'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(oldest, 3);
        assert_eq!(accounts(&db).unwrap()[0].last_synced_at, Some(99));
    }
}
