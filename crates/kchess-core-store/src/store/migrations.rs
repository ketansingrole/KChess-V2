//! The ordered, append-only schema migrations and `migrate`. `PRAGMA user_version` counts how many
//! have run.

use rusqlite::Connection;

use super::sql;
use kchess_contracts::error::Result;

/// Ordered schema migrations. Append only: an earlier entry is never edited.
pub(crate) const MIGRATIONS: &[&str] = &[
    r#"
  CREATE TABLE IF NOT EXISTS settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    appearance TEXT NOT NULL,
    boardTheme TEXT NOT NULL,
    coordinates TEXT NOT NULL,
    soundEnabled INTEGER NOT NULL,
    soundVolume REAL NOT NULL,
    enginePath TEXT NOT NULL
  );
  CREATE TABLE IF NOT EXISTS accounts (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    connected INTEGER NOT NULL,
    lastSyncedAt INTEGER
  );
  CREATE TABLE IF NOT EXISTS games (
    account TEXT NOT NULL COLLATE NOCASE,
    id TEXT NOT NULL,
    createdAt INTEGER NOT NULL,
    lastMoveAt INTEGER NOT NULL,
    rated INTEGER NOT NULL,
    speed TEXT NOT NULL,
    perf TEXT NOT NULL,
    status TEXT NOT NULL,
    winner TEXT,
    color TEXT NOT NULL,
    opponent TEXT NOT NULL,
    opponentRating INTEGER,
    playerRating INTEGER,
    ratingDiff INTEGER,
    opening TEXT,
    moves TEXT NOT NULL,
    pgn TEXT,
    PRIMARY KEY (account, id)
  );
  CREATE INDEX IF NOT EXISTS idx_games_account_created ON games (account, createdAt DESC);
  CREATE INDEX IF NOT EXISTS idx_games_created ON games (createdAt DESC);
  CREATE TABLE IF NOT EXISTS tokens (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    encrypted TEXT NOT NULL
  );
  CREATE TABLE IF NOT EXISTS api_cache (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    fetchedAt INTEGER NOT NULL
  );
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN premove INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN promotion TEXT NOT NULL DEFAULT 'ask';
  ALTER TABLE settings ADD COLUMN showLegalMoves INTEGER NOT NULL DEFAULT 1;
  "#,
    r#"
  CREATE TABLE IF NOT EXISTS usage (
    account TEXT NOT NULL COLLATE NOCASE,
    kind TEXT NOT NULL,
    requests INTEGER NOT NULL DEFAULT 0,
    bytesIn INTEGER NOT NULL DEFAULT 0,
    since INTEGER NOT NULL,
    PRIMARY KEY (account, kind)
  );
  "#,
    r#"
  CREATE TABLE IF NOT EXISTS dismissed_friends (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    dismissedAt INTEGER NOT NULL
  );
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN pieceSet TEXT NOT NULL DEFAULT 'cburnett';
  ALTER TABLE settings ADD COLUMN pieceAnimation TEXT NOT NULL DEFAULT 'normal';
  ALTER TABLE settings ADD COLUMN notificationsEnabled INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN notifyWhen TEXT NOT NULL DEFAULT 'away';
  ALTER TABLE settings ADD COLUMN notifyOpponentMove INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN notifyLowTime INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN notifyGameEvents INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN notifyComputerMove INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN notifySound INTEGER NOT NULL DEFAULT 0;
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN notifyActive INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE settings ADD COLUMN notifyBackground INTEGER NOT NULL DEFAULT 1;
  UPDATE settings SET notifyActive = (notifyWhen = 'always');
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN colorTheme TEXT NOT NULL DEFAULT 'kchess';
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN lightTheme TEXT NOT NULL DEFAULT 'kchess';
  ALTER TABLE settings ADD COLUMN darkTheme TEXT NOT NULL DEFAULT 'kchess';
  UPDATE settings SET lightTheme = colorTheme, darkTheme = colorTheme;
  "#,
    r#"
  CREATE TABLE IF NOT EXISTS puzzles (
    id TEXT PRIMARY KEY,
    fen TEXT NOT NULL,
    moves TEXT NOT NULL,
    rating INTEGER NOT NULL,
    plays INTEGER NOT NULL DEFAULT 0,
    themes TEXT NOT NULL
  );
  CREATE INDEX IF NOT EXISTS idx_puzzles_rating ON puzzles (rating);
  CREATE TABLE IF NOT EXISTS puzzle_meta (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    importedAt INTEGER NOT NULL,
    count INTEGER NOT NULL
  );
  CREATE TABLE IF NOT EXISTS runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    variant TEXT NOT NULL DEFAULT '',
    score REAL NOT NULL,
    detail TEXT NOT NULL DEFAULT '{}',
    playedAt INTEGER NOT NULL
  );
  CREATE INDEX IF NOT EXISTS idx_runs_kind ON runs (kind, variant, playedAt DESC);
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN voicePushToTalk INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE settings ADD COLUMN voiceConfirmMoves INTEGER NOT NULL DEFAULT 1;
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN voiceHistory INTEGER NOT NULL DEFAULT 1;
  CREATE TABLE IF NOT EXISTS voice_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at INTEGER NOT NULL,
    source TEXT NOT NULL,
    heard TEXT NOT NULL,
    confidence REAL NOT NULL,
    words TEXT NOT NULL DEFAULT '[]',
    outcome TEXT NOT NULL,
    parsed TEXT,
    expected TEXT,
    fen TEXT,
    retryOf INTEGER
  );
  CREATE INDEX IF NOT EXISTS idx_voice_log_at ON voice_log (at DESC);
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN updateAutoCheck INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN updateAutoDownload INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN updateInstallOnQuit INTEGER NOT NULL DEFAULT 1;
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN engineLevels TEXT NOT NULL DEFAULT 'beginner,club,expert,fm,im,gm,max';
  "#,
    r#"
  ALTER TABLE settings ADD COLUMN reviewAuto TEXT NOT NULL DEFAULT 'recent';
  ALTER TABLE settings ADD COLUMN reviewOnBattery INTEGER NOT NULL DEFAULT 0;
  CREATE TABLE IF NOT EXISTS reviews (
    key TEXT PRIMARY KEY,
    gameId TEXT,
    source TEXT NOT NULL,
    complete INTEGER NOT NULL,
    depth INTEGER NOT NULL,
    data TEXT NOT NULL,
    summary TEXT NOT NULL,
    updatedAt INTEGER NOT NULL
  );
  CREATE INDEX IF NOT EXISTS idx_reviews_game ON reviews (gameId);
  CREATE TABLE IF NOT EXISTS lichess_review_checks (
    id TEXT PRIMARY KEY,
    checkedAt INTEGER NOT NULL
  );
  "#,
    r#"
  ALTER TABLE puzzle_meta ADD COLUMN bytes INTEGER NOT NULL DEFAULT 0;
  UPDATE puzzle_meta SET bytes = COALESCE((SELECT SUM(LENGTH(id) + LENGTH(fen) + LENGTH(moves) + LENGTH(themes) + 24) FROM puzzles), 0);
  "#,
    r#"CREATE TABLE IF NOT EXISTS position_lookups (
    key TEXT PRIMARY KEY, data TEXT NOT NULL, fetchedAt INTEGER NOT NULL
  );"#,
    r#"CREATE TABLE pending_game_sync (
    account TEXT NOT NULL COLLATE NOCASE REFERENCES accounts(username) ON DELETE CASCADE,
    id TEXT NOT NULL,
    PRIMARY KEY (account, id)
  );
  INSERT INTO pending_game_sync (account, id)
    SELECT account, id FROM games WHERE status IN ('created', 'started')
      AND account IN (SELECT username FROM accounts);
  DELETE FROM games WHERE status IN ('created', 'started');
  UPDATE accounts SET lastSyncedAt = NULL;
  CREATE INDEX idx_games_page ON games (createdAt DESC, account, id);
  CREATE INDEX idx_games_account_page ON games (account COLLATE NOCASE, createdAt DESC, id);"#,
    r#"CREATE INDEX idx_games_result_page ON games (
    (CASE WHEN winner IS NULL THEN 'draw' WHEN winner = color THEN 'win' ELSE 'loss' END),
    createdAt DESC, account, id);
  CREATE INDEX idx_games_account_result_page ON games (account COLLATE NOCASE,
    (CASE WHEN winner IS NULL THEN 'draw' WHEN winner = color THEN 'win' ELSE 'loss' END),
    createdAt DESC, id);"#,
    r#"ALTER TABLE settings ADD COLUMN receiveChallenges INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN notifyChallenges INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN onlineChat INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN correspondencePoll INTEGER NOT NULL DEFAULT 5;
  ALTER TABLE settings ADD COLUMN zenMode INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE settings ADD COLUMN blindfold INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE settings ADD COLUMN cloudEval INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE settings ADD COLUMN showOpeningName INTEGER NOT NULL DEFAULT 1;"#,
    r#"CREATE TABLE game_reviews (
    gameId TEXT NOT NULL,
    reviewKey TEXT NOT NULL REFERENCES reviews(key) ON DELETE CASCADE,
    PRIMARY KEY (gameId, reviewKey)
  );
  CREATE INDEX idx_game_reviews_key ON game_reviews(reviewKey);
  INSERT INTO game_reviews SELECT gameId, key FROM reviews WHERE gameId IS NOT NULL;"#,
    r#"ALTER TABLE settings ADD COLUMN swipeNavigation INTEGER NOT NULL DEFAULT 1;
  ALTER TABLE settings ADD COLUMN swipeIndicator INTEGER NOT NULL DEFAULT 1;"#,
    r#"CREATE TABLE documents (
    key TEXT PRIMARY KEY,
    body TEXT NOT NULL,
    updatedAt INTEGER NOT NULL
  );
  CREATE TABLE archived_games (
    id TEXT PRIMARY KEY,
    body TEXT NOT NULL,
    seq INTEGER NOT NULL
  );
  CREATE INDEX idx_archived_games_seq ON archived_games(seq);"#,
    r#"CREATE TABLE studies (
    id TEXT PRIMARY KEY,
    body TEXT NOT NULL,
    position INTEGER NOT NULL,
    textUnits INTEGER NOT NULL
  );
  CREATE INDEX idx_studies_position ON studies(position);"#,
    "ALTER TABLE settings ADD COLUMN puzzleAutoNext INTEGER NOT NULL DEFAULT 1;",
    // Lichess's `playTime.total` of the player when their games were last synced: it grows with
    // every finished game, so a larger one in a profile means there are games to sync.
    "ALTER TABLE accounts ADD COLUMN syncedPlayTime INTEGER;",
    "ALTER TABLE settings ADD COLUMN confirmCorrespondence INTEGER NOT NULL DEFAULT 1;",
    "ALTER TABLE settings ADD COLUMN figurineNotation INTEGER NOT NULL DEFAULT 0;",
    // Chess.com players whose games are synced (kept in `games` under `name@chess.com`), and each
    // monthly archive's validators: a month that has ended and was read in full is not asked again.
    r#"CREATE TABLE chesscom_accounts (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    addedAt INTEGER NOT NULL,
    lastSyncedAt INTEGER
  );
  CREATE TABLE chesscom_archives (
    username TEXT NOT NULL COLLATE NOCASE REFERENCES chesscom_accounts(username) ON DELETE CASCADE,
    month TEXT NOT NULL,
    etag TEXT,
    lastModified TEXT,
    complete INTEGER NOT NULL,
    PRIMARY KEY (username, month)
  );"#,
    // The library's aggregates (the overview's records by player and against tracked players, a
    // page total filtered by rated or searched by opponent or opening) read only these columns:
    // covered by this index they scan it instead of every game's row with its moves and PGN.
    r#"CREATE INDEX idx_games_summary ON games (account COLLATE NOCASE, opponent COLLATE NOCASE,
    color, winner, rated, opening);"#,
    // Running in the background: opening at login, what closing the window does and the tray or
    // menu bar icon.
    r#"ALTER TABLE settings ADD COLUMN openAtLogin INTEGER NOT NULL DEFAULT 0;
  ALTER TABLE settings ADD COLUMN closeAction TEXT NOT NULL DEFAULT 'default';
  ALTER TABLE settings ADD COLUMN showTrayIcon INTEGER NOT NULL DEFAULT 1;"#,
    // Logins of an earlier release's database, recorded by its import: each start seals the
    // waiting ones and reconnects their accounts, a few starts at most, and a login sealed or given
    // up on (`scrub`) stays until its plaintext is gone from that database
    // (`import::due_legacy_logins`). `username` is empty for a login of no account.
    r#"CREATE TABLE legacy_logins (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    connect INTEGER NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    scrub INTEGER NOT NULL DEFAULT 0
  );"#,
    // An earlier release's database that could not be read when this profile was new: its import
    // waits for a start that can read it, even after the profile has data of its own, and then
    // adds only what the profile does not have (`import::migrate`).
    r#"CREATE TABLE legacy_import (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    deferredAt INTEGER NOT NULL
  );"#,
    // What's new before an update installs: the notes of the release it brings.
    r#"ALTER TABLE settings ADD COLUMN updateShowNotes INTEGER NOT NULL DEFAULT 1;"#,
    // Lichess's Highlight setting: the last move, a check and a dragged piece's square marked.
    r#"ALTER TABLE settings ADD COLUMN highlightMoves INTEGER NOT NULL DEFAULT 1;"#,
    // Several premoves in a line, each played as its turn comes: off, as on Lichess.
    r#"ALTER TABLE settings ADD COLUMN premoveQueue INTEGER NOT NULL DEFAULT 0;"#,
    // An alert when a player on the Following list starts a game: on, as the other alerts.
    r#"ALTER TABLE settings ADD COLUMN notifyFollowing INTEGER NOT NULL DEFAULT 1;"#,
    // Each played game's size, as the archive's limit counts it, in an index of its own: a move's
    // save checks the limit from the index rather than reading every other game
    // (`library::write_game`).
    r#"CREATE INDEX idx_archived_games_size ON archived_games(id, length(body));"#,
    // An added player's games announced as they start, unless the player turned that one off.
    r#"ALTER TABLE accounts ADD COLUMN gameAlerts INTEGER NOT NULL DEFAULT 1;"#,
    // A synced game by its id alone: a review's game (`library::mistake_games`), a pasted link's
    // (`games::synced_game`, first account by name) and whether another account still has it
    // (`games::purge_account_data`). The primary key starts with the account, so each of them
    // scanned every game.
    r#"CREATE INDEX idx_games_id ON games (id, account);"#,
    // A study's chapters, one row each: two chapters of a study can no longer share an id (one
    // removed with the other once took both). Chapters that did share one keep the first's, the
    // others theirs with their place added. A study whose body cannot be read keeps it whole, so
    // it still reads as damaged.
    r#"CREATE TABLE study_chapters (
    study TEXT NOT NULL REFERENCES studies(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    position INTEGER NOT NULL,
    body TEXT NOT NULL,
    PRIMARY KEY (study, id)
  );
  CREATE TEMP TABLE split_studies AS
  SELECT id FROM studies
  WHERE json_valid(body) AND json_type(body, '$.chapters') = 'array'
    AND NOT EXISTS (
      SELECT 1 FROM json_each(body, '$.chapters') c WHERE json_type(c.value, '$.id') IS NOT 'text'
    );
  INSERT INTO study_chapters (study, id, position, body)
  SELECT study,
         CASE WHEN n = 1 THEN id ELSE id || '~' || position END,
         position,
         CASE WHEN n = 1 THEN body ELSE json_set(body, '$.id', id || '~' || position) END
  FROM (
    SELECT s.id AS study, json_extract(c.value, '$.id') AS id, CAST(c.key AS INTEGER) AS position,
           c.value AS body,
           ROW_NUMBER() OVER (
             PARTITION BY s.id, json_extract(c.value, '$.id') ORDER BY CAST(c.key AS INTEGER)
           ) AS n
    FROM studies s, json_each(s.body, '$.chapters') c
    WHERE s.id IN (SELECT id FROM split_studies)
  );
  UPDATE studies SET body = json_remove(body, '$.chapters')
  WHERE id IN (SELECT id FROM split_studies);
  DROP TABLE split_studies;"#,
];

/// Apply every migration newer than the database's `user_version`, each in its own transaction.
/// A newer release migrated a profile past this list: its tables have columns this one would drop
/// or reset on its next save, so it is not opened at all (docs/shared-core.md).
pub fn migrate(db: &Connection) -> Result<()> {
    sql::migrate(
        db,
        MIGRATIONS,
        "This profile was used by a newer KChess. Update KChess to open it.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(db: &Connection) -> i64 {
        db.query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap()
    }

    /// An older core never opens a profile a newer release migrated, even alone.
    #[test]
    fn a_profile_migrated_by_a_newer_release_is_refused() {
        let db = Connection::open_in_memory().unwrap();
        migrate(&db).unwrap();
        let newer = MIGRATIONS.len() as i64 + 1;
        db.execute_batch(&format!("PRAGMA user_version = {newer}"))
            .unwrap();
        let refused = migrate(&db).unwrap_err();
        assert!(
            refused.message.contains("newer KChess"),
            "{}",
            refused.message
        );
        assert_eq!(version(&db), newer, "the newer schema is left as it was");
    }

    #[test]
    fn a_fresh_database_reaches_the_latest_version_and_migrating_again_changes_nothing() {
        let db = Connection::open_in_memory().unwrap();
        migrate(&db).unwrap();
        assert_eq!(version(&db), MIGRATIONS.len() as i64);
        let schema: String = db
            .query_row(
                "SELECT group_concat(sql, ';') FROM sqlite_master ORDER BY name",
                [],
                |row| row.get(0),
            )
            .unwrap();
        migrate(&db).unwrap();
        let again: String = db
            .query_row(
                "SELECT group_concat(sql, ';') FROM sqlite_master ORDER BY name",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(schema, again);
    }

    /// Each chapter becomes a row of its own. Chapters that shared an id (a restore stored them,
    /// and removing one took both) keep their text under ids of their own; a body that cannot be
    /// read stays whole, still damaged, rather than losing its chapters.
    #[test]
    fn a_study_s_chapters_become_rows_with_ids_of_their_own() {
        let db = Connection::open_in_memory().unwrap();
        let split = MIGRATIONS
            .iter()
            .position(|sql| sql.contains("CREATE TABLE study_chapters"))
            .unwrap();
        for sql in &MIGRATIONS[..split] {
            db.execute_batch(sql).unwrap();
        }
        db.execute_batch(&format!("PRAGMA user_version = {split}"))
            .unwrap();
        let twice = serde_json::json!({
            "id": "s1", "name": "Openings", "pgn": "1. e4 *", "updatedAt": 1,
            "chapters": [
                {"id": "c", "name": "Main", "pgn": "1. e4 *"},
                {"id": "c", "name": "Side", "pgn": "1. d4 *"},
                {"id": "d", "name": "Third", "pgn": "1. c4 *"},
            ],
        });
        for (id, body, position) in [
            ("s1", twice.to_string(), 0),
            ("s2", "{not json".to_string(), 1),
        ] {
            db.execute(
                "INSERT INTO studies (id, body, position, textUnits) VALUES (?1, ?2, ?3, 10)",
                rusqlite::params![id, body, position],
            )
            .unwrap();
        }
        migrate(&db).unwrap();
        let chapters: Vec<(String, i64, String)> = db
            .prepare(
                "SELECT id, position, json_extract(body, '$.name') FROM study_chapters
                 WHERE study = 's1' ORDER BY position",
            )
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            chapters,
            [
                ("c".into(), 0, "Main".into()),
                ("c~1".into(), 1, "Side".into()),
                ("d".into(), 2, "Third".into()),
            ]
        );
        let moved: Option<String> = db
            .query_row(
                "SELECT json_extract(body, '$.chapters') FROM studies WHERE id = 's1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(moved, None, "the study's row no longer holds its chapters");
        let damaged: String = db
            .query_row("SELECT body FROM studies WHERE id = 's2'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(damaged, "{not json");
        // Two chapters of a study can no longer share an id.
        let refused = db.execute(
            "INSERT INTO study_chapters (study, id, position, body) VALUES ('s1', 'd', 3, '{}')",
            [],
        );
        assert!(refused.is_err());
    }

    /// The one-time backfill keeps completed games and resets cursors once.
    #[test]
    fn appends_a_one_time_backfill_migration_without_losing_completed_games() {
        let db = Connection::open_in_memory().unwrap();
        let backfill = MIGRATIONS
            .iter()
            .position(|sql| sql.contains("CREATE TABLE pending_game_sync"))
            .unwrap();
        for sql in &MIGRATIONS[..backfill] {
            db.execute_batch(sql).unwrap();
        }
        db.execute_batch(&format!("PRAGMA user_version = {backfill}"))
            .unwrap();
        db.execute_batch(
            "INSERT INTO accounts (username, connected, lastSyncedAt) VALUES ('Alice', 1, 1000);",
        )
        .unwrap();
        for (id, status) in [("Pending1", "started"), ("Finished", "mate")] {
            db.execute(
                "INSERT INTO games (account, id, createdAt, lastMoveAt, rated, speed, perf, status, color, opponent, moves) VALUES ('Alice', ?1, 1, 1, 1, 'blitz', 'blitz', ?2, 'white', 'Bob', 'e4')",
                [id, status],
            )
            .unwrap();
        }
        migrate(&db).unwrap();
        let synced: Option<i64> = db
            .query_row("SELECT lastSyncedAt FROM accounts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(synced, None);
        let pending: String = db
            .query_row("SELECT id FROM pending_game_sync", [], |row| row.get(0))
            .unwrap();
        assert_eq!(pending, "Pending1");
        let finished: String = db
            .query_row("SELECT id FROM games", [], |row| row.get(0))
            .unwrap();
        assert_eq!(finished, "Finished");
        db.execute_batch("UPDATE accounts SET lastSyncedAt = 2000")
            .unwrap();
        migrate(&db).unwrap();
        let synced: Option<i64> = db
            .query_row("SELECT lastSyncedAt FROM accounts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(synced, Some(2000));
    }
}
