//! The one-time imports an empty profile takes from earlier releases: the JSON backup `kchess-data.json` with its `lichess-tokens.json`, or else the earlier main database.
//!
//! Tokens: the JSON backup already holds encrypted tokens, which are stored as they are. The earlier
//! database holds plaintext tokens; they are returned to the caller, which encrypts them with the
//! OS credential store (Rust never sees it) and stores them with `games::import_token_ciphertext`.

use std::fs;
use std::path::Path;

use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params_from_iter};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Map, Value, json};

use super::StoreContext;
use super::decode::{Listed, Loose, Object, into_object, object, present};
use super::games::{
    GameRows, MAX_GAMES, keep_pending, save_settings, settings_from_stored, sql_json, to_sql,
};
use super::sql::{Sql as _, transaction};
use crate::host::Level;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::Settings;
use kchess_domain::js;

/// A plaintext token from an earlier release, for the caller to encrypt and store.
pub struct PlainToken {
    /// NULL stays NULL, as the earlier database stored it.
    pub account: Option<String>,
    pub token: String,
}

fn log(ctx: &StoreContext, level: Level, message: &str) {
    ctx.host.log(level, "store", message);
}

/// Whether `migrate` could import an earlier database's tokens: the profile is empty and that
/// database exists. Only then does the caller ask the OS secret store whether encryption is
/// available (asking can show a keychain prompt).
pub fn legacy_import_pending(ctx: &StoreContext) -> Result<bool> {
    let exists = ctx
        .config
        .legacy_database_path
        .as_deref()
        .is_some_and(std::path::Path::exists);
    Ok(exists && (deferred(ctx.db)? || profile_empty(ctx)?))
}

/// Whether an earlier database's import waits for a start that can read it (`legacy_import`).
fn deferred(db: &Connection) -> Result<bool> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM legacy_import)", [], |row| {
        row.get(0)
    })
    .sql()
}

/// Records that the earlier database's import waits for a later start, or that it no longer does.
fn set_deferred(db: &Connection, waiting: bool) -> Result<()> {
    if waiting {
        db.execute(
            "INSERT OR IGNORE INTO legacy_import (id, deferredAt) VALUES (1, ?)",
            [crate::time::now_ms()],
        )
    } else {
        db.execute("DELETE FROM legacy_import", [])
    }
    .sql()?;
    Ok(())
}

fn profile_empty(ctx: &StoreContext) -> Result<bool> {
    let db = ctx.db;
    let count = |sql: &str| -> Result<i64> { db.query_row(sql, [], |row| row.get(0)).sql() };
    let settings = db
        .query_row("SELECT id FROM settings WHERE id = 1", [], |row| {
            row.get::<_, i64>(0)
        })
        .optional()
        .sql()?;
    Ok(count("SELECT COUNT(*) AS n FROM accounts")? == 0
        && count("SELECT COUNT(*) AS n FROM games")? == 0
        && count("SELECT COUNT(*) AS n FROM tokens")? == 0
        && settings.is_none())
}

/// Import from an earlier release if the profile is empty; a profile with anything in it is left
/// alone, unless its earlier database could not be read when the profile was new (`legacy_import`):
/// that import is retried on every start until it reads, and then only adds what the profile does
/// not have yet. 2026-11-24: a start that could not read it, followed by one setting changed,
/// left the earlier games out for good.
pub fn migrate(ctx: &StoreContext) -> Result<()> {
    if profile_empty(ctx)? {
        if from_json(ctx)? {
            return Ok(());
        }
        from_legacy(ctx, Target::Empty);
    } else if deferred(ctx.db)? {
        from_legacy(ctx, Target::Used);
    }
    Ok(())
}

/// The profile an earlier database is imported into.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    /// Nothing in it yet: everything is taken.
    Empty,
    /// Used since a start that could not read the earlier database: its settings, accounts,
    /// games and logins stay as they are, and only what it lacks is added.
    Used,
}

/// A JSON file, or why it could not be read or parsed.
fn read_json(path: &Path) -> std::result::Result<Value, String> {
    fs::read_to_string(path)
        .map_err(|cause| cause.to_string())
        .and_then(|text| serde_json::from_str(&text).map_err(|cause| cause.to_string()))
}

/// The JSON backup `kchess-data.json` an earlier release wrote. Not an object, it has none of
/// these; a key absent or null is none.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Backup {
    /// Not an object: none. Read key by key over the defaults (`settings_from_stored`), each
    /// setting by its own rules: its shape is open.
    settings: Loose<Map<String, Value>>,
    accounts: Option<Listed<Object<BackupAccount>>>,
    /// Each game as it was saved (see [`ImportGame`]).
    games: Option<Listed<Value>>,
}

/// One of the backup's accounts.
#[derive(Default, Deserialize)]
#[serde(default)]
struct BackupAccount {
    username: Loose<String>,
    /// Judged by its truthiness: any shape.
    connected: Option<Value>,
}

/// A game to import: as it was saved, which is written as it is (`GameRows::write` binds each
/// column of any shape), and what the import reads of it.
struct ImportGame {
    saved: Value,
    view: GameView,
}

/// What the import reads of a saved game; a game that is not an object has none of it.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GameView {
    /// Judged by `is_game_in_progress`, which reads any shape (absent, null or empty: live).
    status: Option<Value>,
    /// An earlier database's game always has a text account (`legacy_game`).
    account: Loose<String>,
    /// Bound as `to_sql` binds any value.
    id: Option<Value>,
    /// `Number(createdAt)`: absent is NaN, null is 0.
    #[serde(deserialize_with = "present")]
    created_at: Option<Value>,
}

impl ImportGame {
    fn new(saved: Value) -> Self {
        let view = object(&saved).unwrap_or_default();
        ImportGame { saved, view }
    }

    fn in_progress(&self) -> bool {
        kchess_domain::records::games::is_game_in_progress(self.view.status.as_ref())
    }
}

/// The JSON backup's games, newest first, at most `MAX_GAMES`. Games that are not a list fail
/// the whole import, not one game.
fn newest_games(games: Option<Listed<Value>>) -> Result<Vec<ImportGame>> {
    let mut games: Vec<ImportGame> = match games {
        None => Vec::new(),
        Some(Listed::List(items)) => items.into_iter().map(ImportGame::new).collect(),
        Some(Listed::Other) => {
            return Err(CoreError::new("The old profile's games are not a list."));
        }
    };
    // `sort((a, b) => b.createdAt - a.createdAt)`, newest first. A missing or invalid time sorts
    // last: treating NaN as equal to everything is not a total order, and Rust's sort may panic
    // on one (poisoning the database lock).
    let created = |game: &ImportGame| {
        let time = js::to_number(game.view.created_at.as_ref());
        if time.is_nan() {
            f64::NEG_INFINITY
        } else {
            time
        }
    };
    games.sort_by(|a, b| created(b).total_cmp(&created(a)));
    games.truncate(MAX_GAMES as usize);
    Ok(games)
}

/// The JSON backup's accounts, each with a name (none when the backup has no list).
fn insert_backup_accounts(
    db: &Connection,
    accounts: Option<&Listed<Object<BackupAccount>>>,
) -> Result<()> {
    let accounts = match accounts {
        None => &[][..],
        Some(Listed::List(accounts)) => accounts.as_slice(),
        Some(Listed::Other) => {
            return Err(CoreError::new("The old profile's accounts are not a list."));
        }
    };
    for account in accounts.iter().filter_map(|account| account.0.as_ref()) {
        // `accounts.username` is a nullable primary key; a NULL row breaks every load.
        let Some(username) = account
            .username
            .0
            .as_ref()
            .filter(|name| !name.trim().is_empty())
        else {
            continue;
        };
        db.execute(
            "INSERT OR REPLACE INTO accounts (username, connected, lastSyncedAt) VALUES (?, ?, ?)",
            params_from_iter([
                SqlValue::Text(username.clone()),
                SqlValue::Integer(i64::from(!js::falsy(account.connected.as_ref()))),
                SqlValue::Null,
            ]),
        )
        .sql()?;
    }
    Ok(())
}

/// The token backup's encrypted tokens by account, stored as they are (each bound as `to_sql`
/// binds any value); None when the backup is not an object.
fn insert_backup_tokens(db: &Connection, tokens: Option<&Map<String, Value>>) -> Result<()> {
    let Some(entries) = tokens else {
        return Err(CoreError::new("tokens is not an object"));
    };
    for (username, encrypted) in entries {
        db.execute(
            "INSERT OR REPLACE INTO tokens (username, encrypted) VALUES (?, ?)",
            params_from_iter([SqlValue::Text(username.clone()), to_sql(Some(encrypted))?]),
        )
        .sql()?;
    }
    Ok(())
}

/// True when the JSON backup was imported (and archived).
fn from_json(ctx: &StoreContext) -> Result<bool> {
    let data_path = ctx.config.data_dir.join("kchess-data.json");
    let token_path = ctx.config.data_dir.join("lichess-tokens.json");
    let raw: Value = match read_json(&data_path) {
        Ok(raw) => raw,
        Err(cause) => {
            log(
                ctx,
                Level::Debug,
                &format!("No JSON backup to migrate: {cause}"),
            );
            return Ok(false);
        }
    };
    if js::falsy(Some(&raw)) {
        return Ok(false);
    }
    let backup: Backup = into_object(raw).unwrap_or_default();
    let settings = backup_settings(&backup.settings.0.unwrap_or_default());
    let accounts = backup.accounts;
    let games = newest_games(backup.games)?;

    let tokens: Option<Option<Map<String, Value>>> = match read_json(&token_path) {
        Ok(value) => Some(serde_json::from_value(value).ok()),
        Err(cause) => {
            log(
                ctx,
                Level::Debug,
                &format!("No token backup to migrate: {cause}"),
            );
            None
        }
    };

    let imported = transaction(ctx.db, || {
        save_settings(ctx.db, &settings)?;
        insert_backup_accounts(ctx.db, accounts.as_ref())?;
        let mut rows = GameRows::new(ctx.db)?;
        for game in &games {
            insert_game(&mut rows, ctx.db, game)?;
        }
        if let Some(tokens) = &tokens {
            insert_backup_tokens(ctx.db, tokens.as_ref())?;
        }
        Ok(())
    });
    if let Err(cause) = imported {
        log(
            ctx,
            Level::Debug,
            &format!("JSON migration failed: {cause}"),
        );
        return Ok(false);
    }

    if let Err(cause) = fs::rename(&data_path, with_bak(&data_path)) {
        log(
            ctx,
            Level::Debug,
            &format!("Could not archive migrated data file: {cause}"),
        );
    }
    if let Err(cause) = fs::rename(&token_path, with_bak(&token_path)) {
        log(
            ctx,
            Level::Debug,
            &format!("Could not archive migrated token file: {cause}"),
        );
    }
    Ok(true)
}

/// Once these of the earlier database's tokens are sealed in this profile (or given up on), delete
/// their plaintext copies, overwriting the freed pages (`secure_delete`), so a backup, a sync tool
/// or another program cannot read a live Lichess login from it. Its games and settings stay, and so
/// do the logins still waiting to be sealed (`legacy_logins`). Answers whether they are gone; a
/// failure (the earlier app still holds it open) is logged, and the next start tries again.
pub fn scrub_legacy_tokens(ctx: &StoreContext, accounts: &[Option<String>]) -> Result<bool> {
    let Some(legacy_path) = ctx.config.legacy_database_path.as_deref() else {
        return Ok(true);
    };
    if accounts.is_empty() || !legacy_path.exists() {
        return Ok(true);
    }
    let scrubbed = Connection::open_with_flags(
        legacy_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .and_then(|legacy| {
        legacy.pragma_update(None, "secure_delete", true)?;
        if !has_columns(&legacy, "lichess_tokens", &[])? {
            return Ok(());
        }
        for account in accounts {
            legacy.execute("DELETE FROM lichess_tokens WHERE username IS ?", [account])?;
        }
        Ok(())
    });
    if let Err(cause) = scrubbed {
        log(
            ctx,
            Level::Warn,
            &format!("The earlier database's Lichess logins could not be removed: {cause}"),
        );
        return Ok(false);
    }
    Ok(true)
}

/// How many starts try to seal a waiting login (`legacy_logins`) before its plaintext is removed
/// unsealed: each may ask the keychain, which someone who refuses it is not asked forever.
pub const LEGACY_LOGIN_ATTEMPTS: i64 = 3;

/// The waiting logins (`legacy_logins`) to seal on this start, and those whose plaintext the
/// caller removes (`scrub_legacy_tokens`) and then forgets (`forget_legacy_logins`): sealed, given
/// up on, or of no account. `None` is a login of no account.
#[derive(Default)]
pub struct LegacyLogins {
    pub due: Vec<PlainToken>,
    pub done: Vec<Option<String>>,
}

/// The name a login of no account is recorded under.
const NO_ACCOUNT: &str = "";

fn recorded(account: Option<&str>) -> &str {
    account.unwrap_or(NO_ACCOUNT)
}

/// The account a recorded login belongs to.
fn account_of(username: String) -> Option<String> {
    (username != NO_ACCOUNT).then_some(username)
}

/// The waiting logins due now, read from the earlier database, each counted as one attempt. One
/// whose account was removed or connected again since, or that was tried `LEGACY_LOGIN_ATTEMPTS`
/// times, is given up on: its plaintext is removed. One the earlier database no longer holds is
/// forgotten. When the earlier database cannot be read, nothing changes and nothing is counted.
pub fn due_legacy_logins(ctx: &StoreContext) -> Result<LegacyLogins> {
    let db = ctx.db;
    let waiting: Vec<(String, i64, bool)> = {
        let mut statement = db
            .prepare("SELECT username, attempts, scrub FROM legacy_logins")
            .sql()?;
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .sql()?
            .collect::<rusqlite::Result<_>>()
            .sql()?
    };
    if waiting.is_empty() {
        return Ok(LegacyLogins::default());
    }
    let legacy = match ctx
        .config
        .legacy_database_path
        .as_deref()
        .filter(|path| path.exists())
    {
        None => None,
        Some(path) => match Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) {
            Ok(legacy) => Some(legacy),
            Err(cause) => {
                log(
                    ctx,
                    Level::Warn,
                    &format!("The earlier database's logins cannot be read yet: {cause}"),
                );
                return Ok(LegacyLogins::default());
            }
        },
    };
    let mut logins = LegacyLogins::default();
    transaction(db, || {
        for (username, attempts, scrub) in &waiting {
            if *scrub {
                logins.done.push(account_of(username.clone()));
                continue;
            }
            let token = match legacy_token(legacy.as_ref(), username) {
                Ok(token) => token,
                Err(cause) => {
                    log(
                        ctx,
                        Level::Warn,
                        &format!("The earlier database's logins cannot be read yet: {cause}"),
                    );
                    continue;
                }
            };
            let Some((account, token)) = token else {
                // Gone from the earlier database: nothing to seal or remove.
                db.execute("DELETE FROM legacy_logins WHERE username = ?", [username])
                    .sql()?;
                continue;
            };
            let unsealed: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM accounts WHERE username = ?1 COLLATE NOCASE)
                     AND NOT EXISTS(SELECT 1 FROM tokens WHERE username = ?1 COLLATE NOCASE)",
                    [username],
                    |row| row.get(0),
                )
                .sql()?;
            if account.is_some() && unsealed && *attempts < LEGACY_LOGIN_ATTEMPTS {
                db.execute(
                    "UPDATE legacy_logins SET attempts = attempts + 1 WHERE username = ?",
                    [username],
                )
                .sql()?;
                logins.due.push(PlainToken { account, token });
                continue;
            }
            db.execute(
                "UPDATE legacy_logins SET scrub = 1 WHERE username = ?",
                [username],
            )
            .sql()?;
            logins.done.push(account);
        }
        Ok(())
    })?;
    Ok(logins)
}

/// The account and plaintext token of a recorded login in the earlier database, if it holds one.
/// `Err` when the earlier database cannot be read now: a busy or damaged file is not a login
/// gone, which a read failure once counted as, and the login was never sealed nor removed.
fn legacy_token(
    legacy: Option<&Connection>,
    username: &str,
) -> rusqlite::Result<Option<(Option<String>, String)>> {
    let Some(legacy) = legacy else {
        return Ok(None);
    };
    if !has_columns(legacy, "lichess_tokens", &["username", "token"])? {
        return Ok(None);
    }
    legacy
        .query_row(
            "SELECT username, token FROM lichess_tokens
             WHERE (username IS ?1 OR (?1 IS NOT NULL AND username = ?1 COLLATE NOCASE))
               AND token IS NOT NULL LIMIT 1",
            [account_of(username.to_string())],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
}

/// The logins whose plaintext is gone from the earlier database: no longer recorded.
pub fn forget_legacy_logins(db: &Connection, accounts: &[Option<String>]) -> Result<()> {
    transaction(db, || {
        for account in accounts {
            db.execute(
                "DELETE FROM legacy_logins WHERE username = ? COLLATE NOCASE",
                [recorded(account.as_deref())],
            )
            .sql()?;
        }
        Ok(())
    })
}

/// A waiting login sealed at last: stored, its account connected as it was imported, and its
/// plaintext left to remove (`scrub`), in one transaction.
pub fn restore_legacy_login(db: &Connection, username: &str, encrypted: &str) -> Result<()> {
    transaction(db, || {
        db.execute(
            "INSERT OR REPLACE INTO tokens (username, encrypted) VALUES (?, ?)",
            rusqlite::params![username, encrypted],
        )
        .sql()?;
        db.execute(
            "UPDATE accounts SET connected = (SELECT connect FROM legacy_logins
               WHERE username = ?1 COLLATE NOCASE)
             WHERE username = ?1 COLLATE NOCASE
               AND EXISTS(SELECT 1 FROM legacy_logins WHERE username = ?1 COLLATE NOCASE)",
            [username],
        )
        .sql()?;
        db.execute(
            "UPDATE legacy_logins SET scrub = 1 WHERE username = ? COLLATE NOCASE",
            [username],
        )
        .sql()?;
        Ok(())
    })
}

fn with_bak(path: &Path) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".bak");
    name.into()
}

/// Whether the earlier database has `table` (or a view of that name) with each of `columns`. An
/// older schema lacks some, and has nothing there to import. SQLite's schema answers: a missing
/// table fails a read as any other mistake does (`SQLITE_ERROR`), told apart only by its text.
fn has_columns(db: &Connection, table: &str, columns: &[&str]) -> rusqlite::Result<bool> {
    let mut statement = db.prepare("SELECT name FROM pragma_table_info(?1)")?;
    let found = statement
        .query_map([table], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(!found.is_empty()
        && columns
            .iter()
            .all(|column| found.iter().any(|name| name.eq_ignore_ascii_case(column))))
}

/// The earlier main database, read only. Its logins are recorded in the same transaction as
/// waiting to be sealed (`legacy_logins`), their accounts disconnected until they are: the start
/// seals them next (`due_legacy_logins`). Sealed after this import committed, a start that ended
/// before them (KChess quit at the keychain's prompt) left accounts shown connected without a login
/// and their plaintext never retried.
fn from_legacy(ctx: &StoreContext, into: Target) {
    let Some(legacy_path) = ctx
        .config
        .legacy_database_path
        .as_deref()
        .filter(|path| path.exists())
    else {
        // Gone since (or never there): nothing waits to be imported.
        if into == Target::Used {
            set_deferred(ctx.db, false).log_failure(ctx);
        }
        return;
    };
    let legacy = match Connection::open_with_flags(
        legacy_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(legacy) => legacy,
        Err(cause) => {
            log(
                ctx,
                Level::Debug,
                &format!(
                    "No legacy database to migrate: {} {cause}",
                    legacy_path.display()
                ),
            );
            set_deferred(ctx.db, true).log_failure(ctx);
            return;
        }
    };
    let Some(LegacyRows {
        settings: setting_rows,
        accounts: account_rows,
        games: game_rows,
        tokens: token_rows,
    }) = read_legacy_rows(ctx, &legacy)
    else {
        log(
            ctx,
            Level::Warn,
            "The earlier database could not be read; its import is retried on the next start.",
        );
        set_deferred(ctx.db, true).log_failure(ctx);
        return;
    };

    let settings = legacy_settings(&setting_rows);

    let games: Vec<ImportGame> = game_rows
        .iter()
        .map(|row| ImportGame::new(legacy_game(row)))
        .collect();
    // The accounts with a login to seal (a NULL token is none), and whether there is a login of
    // no account, whose plaintext is only removed.
    let logins: Vec<Option<String>> = token_rows
        .iter()
        .filter(|row| !matches!(row[1], SqlValue::Null))
        .map(|row| match &row[0] {
            SqlValue::Null => None,
            name => Some(js::to_string(Some(&sql_json(name.clone())))),
        })
        .collect();

    let used = into == Target::Used;
    let imported = transaction(ctx.db, || {
        // A used profile keeps the settings chosen in it.
        let chosen = used
            && ctx
                .db
                .query_row("SELECT EXISTS(SELECT 1 FROM settings)", [], |row| {
                    row.get::<_, bool>(0)
                })
                .sql()?;
        if !chosen {
            save_settings(ctx.db, &settings)?;
        }
        insert_legacy_accounts(ctx.db, &account_rows, used)?;
        let mut rows = GameRows::new(ctx.db)?;
        for game in &games {
            // A game the used profile has (synced since, with its PGN) stays as it is.
            if used && stored_game(ctx.db, game)? {
                continue;
            }
            insert_game(&mut rows, ctx.db, game)?;
        }
        if used {
            for account in games
                .iter()
                .filter_map(|game| game.view.account.0.as_deref())
            {
                super::games::trim_games(ctx.db, account)?;
            }
        }
        record_legacy_logins(ctx.db, &logins, used)?;
        set_deferred(ctx.db, false)
    });
    if let Err(cause) = imported {
        log(
            ctx,
            Level::Warn,
            &format!("Legacy migration failed: {cause}"),
        );
        set_deferred(ctx.db, true).log_failure(ctx);
    }
}

/// What the import reads from the earlier database.
struct LegacyRows {
    settings: Vec<Vec<SqlValue>>,
    accounts: Vec<Vec<SqlValue>>,
    games: Vec<Vec<SqlValue>>,
    tokens: Vec<Vec<SqlValue>>,
}

/// The earlier database's settings, accounts, newest games and logins; a table an older schema
/// lacks is empty. None when any could not be read (busy, damaged, unreadable).
fn read_legacy_rows(ctx: &StoreContext, legacy: &Connection) -> Option<LegacyRows> {
    let unreadable = std::cell::Cell::new(false);
    let rows = |table: &str, columns: &[&str], rest: &str| -> Vec<Vec<SqlValue>> {
        // One table unavailable defers the whole import: the rest are not read, each of which
        // would wait out the busy timeout again on a file another program holds (2026-12-06: four
        // waits held a Windows runner's first call for 20 s).
        if unreadable.get() {
            return Vec::new();
        }
        let width = columns.len();
        let read = || -> rusqlite::Result<Vec<Vec<SqlValue>>> {
            if !has_columns(legacy, table, columns)? {
                // An older schema without them has nothing to import.
                log(
                    ctx,
                    Level::Debug,
                    &format!("The earlier database has no {table} to import."),
                );
                return Ok(Vec::new());
            }
            let sql = format!("SELECT {} FROM {table}{rest}", columns.join(", "));
            let mut statement = legacy.prepare(&sql)?;
            let mut out = Vec::new();
            let mut cursor = statement.query([])?;
            while let Some(row) = cursor.next()? {
                out.push(
                    (0..width)
                        .map(|index| row.get::<_, SqlValue>(index))
                        .collect::<rusqlite::Result<Vec<_>>>()?,
                );
            }
            Ok(out)
        };
        match read() {
            Ok(found) => found,
            Err(cause) => {
                // Busy, damaged or unreadable: a partial import must not commit, never to be
                // retried.
                unreadable.set(true);
                log(
                    ctx,
                    Level::Debug,
                    &format!("The earlier database's {table} are unavailable: {cause}"),
                );
                Vec::new()
            }
        }
    };
    let setting_rows = rows("app_settings", &["key", "value"], "");
    let account_rows = rows(
        "lichess_accounts",
        &["username", "auth_kind", "last_synced_at"],
        "",
    );
    let game_rows = rows(
        "lichess_games",
        &[
            "game_id",
            "account_username",
            "played_at",
            "rated",
            "speed",
            "perf",
            "status",
            "winner",
            "color",
            "opponent_name",
            "opponent_rating",
            "player_rating",
            "rating_diff",
            "opening_name",
            "moves",
        ],
        " ORDER BY played_at DESC LIMIT 5000",
    );
    let token_rows = rows("lichess_tokens", &["username", "token"], "");
    if unreadable.get() {
        return None;
    }
    Some(LegacyRows {
        settings: setting_rows,
        accounts: account_rows,
        games: game_rows,
        tokens: token_rows,
    })
}

/// The settings an earlier database's `app_settings` rows chose, the rest left at their defaults.
fn legacy_settings(rows: &[Vec<SqlValue>]) -> Settings {
    let get = |key: &str| -> SqlValue {
        rows.iter()
            .find(|row| matches!(&row[0], SqlValue::Text(name) if name == key))
            .map(|row| row[1].clone())
            .unwrap_or(SqlValue::Null)
    };
    let or_default = |value: SqlValue, fallback: Value| match value {
        SqlValue::Null => fallback,
        other => sql_json(other),
    };
    // A missing setting never equals a string and is false.
    let text = |value: SqlValue| match value {
        SqlValue::Null => String::new(),
        other => js::to_string(Some(&sql_json(other))),
    };
    let appearance = text(get("app.appearance_mode"));
    let theme_preset = text(get("board.theme_preset"));
    let sound_enabled = text(get("sound.enabled")) != "false";
    let volume = js::to_number(Some(&or_default(get("sound.volume"), json!(70))));
    let custom = text(get("engine.custom_path"));
    let managed = text(get("engine.managed_path"));
    let engine_path = if !custom.is_empty() {
        custom
    } else if !managed.is_empty() {
        managed
    } else {
        String::new()
    };
    let mut stored = Map::new();
    stored.insert(
        "appearance".into(),
        json!(if appearance == "light" || appearance == "dark" {
            appearance
        } else {
            "system".into()
        }),
    );
    stored.insert(
        "boardTheme".into(),
        json!(if theme_preset == "chess.com" {
            "green"
        } else {
            "brown"
        }),
    );
    stored.insert("soundEnabled".into(), json!(sound_enabled));
    // At most 1, and NaN stays NaN (Rust's `min` would drop it).
    let volume = volume / 100.0;
    stored.insert(
        "soundVolume".into(),
        number_json(if volume.is_nan() {
            volume
        } else {
            volume.min(1.0)
        }),
    );
    stored.insert("enginePath".into(), json!(engine_path));
    backup_settings(&stored)
}

/// The earlier database's accounts with a name. A used profile keeps its own accounts, in any
/// case, as they are.
fn insert_legacy_accounts(
    db: &Connection,
    account_rows: &[Vec<SqlValue>],
    used: bool,
) -> Result<()> {
    let account_sql = if used {
        "INSERT OR IGNORE INTO accounts (username, connected, lastSyncedAt) VALUES (?, ?, ?)"
    } else {
        "INSERT OR REPLACE INTO accounts (username, connected, lastSyncedAt) VALUES (?, ?, ?)"
    };
    for row in account_rows {
        if !matches!(&row[0], SqlValue::Text(name) if !name.trim().is_empty()) {
            continue;
        }
        // `accounts.username` compares case-sensitively; a used profile's account of
        // another case is the same Lichess account.
        if used
            && db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM accounts WHERE username = ? COLLATE NOCASE)",
                    [&row[0]],
                    |found| found.get::<_, bool>(0),
                )
                .sql()?
        {
            continue;
        }
        let auth_oauth = matches!(&row[1], SqlValue::Text(kind) if kind == "oauth");
        db.execute(
            account_sql,
            params_from_iter([
                row[0].clone(),
                SqlValue::Integer(i64::from(auth_oauth)),
                SqlValue::Null,
            ]),
        )
        .sql()?;
    }
    Ok(())
}

/// Records the earlier database's logins as waiting to be sealed (`legacy_logins`), their
/// accounts disconnected until they are; a login of no account, or of an account a used profile
/// has its own login for, only waits for its plaintext to be removed.
fn record_legacy_logins(db: &Connection, logins: &[Option<String>], used: bool) -> Result<()> {
    for account in logins {
        match account {
            // A used profile's own login of the account stays, and so does whether the
            // account is connected: the earlier plaintext is only removed.
            Some(name) if used && has_login(db, name)? => {
                db.execute(
                    "INSERT OR REPLACE INTO legacy_logins (username, connect, attempts, scrub)
                         VALUES (?, 0, 0, 1)",
                    [name],
                )
                .sql()?;
            }
            Some(name) => {
                db.execute(
                    "INSERT OR REPLACE INTO legacy_logins (username, connect, attempts, scrub)
                         VALUES (?1, COALESCE((SELECT connected FROM accounts
                           WHERE username = ?1 COLLATE NOCASE), 0), 0, 0)",
                    [name],
                )
                .sql()?;
                db.execute(
                    "UPDATE accounts SET connected = 0 WHERE username = ? COLLATE NOCASE",
                    [name],
                )
                .sql()?;
            }
            None => {
                db.execute(
                    "INSERT OR REPLACE INTO legacy_logins (username, connect, attempts, scrub)
                         VALUES (?, 0, 0, 1)",
                    [NO_ACCOUNT],
                )
                .sql()?;
            }
        }
    }
    Ok(())
}

/// Whether the profile has this game of its account already.
fn stored_game(db: &Connection, game: &ImportGame) -> Result<bool> {
    let account = game
        .view
        .account
        .0
        .clone()
        .map_or(SqlValue::Null, SqlValue::Text);
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM games WHERE account = ? COLLATE NOCASE AND id = ?)",
        params_from_iter([account, to_sql(game.view.id.as_ref())?]),
        |row| row.get(0),
    )
    .sql()
}

/// Whether the profile holds a login of this account.
fn has_login(db: &Connection, account: &str) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM tokens WHERE username = ? COLLATE NOCASE)",
        [account],
        |row| row.get(0),
    )
    .sql()
}

trait LogFailure {
    fn log_failure(self, ctx: &StoreContext);
}

impl LogFailure for Result<()> {
    /// The marker could not be written: the import is decided again on the next start.
    fn log_failure(self, ctx: &StoreContext) {
        if let Err(cause) = self {
            log(
                ctx,
                Level::Warn,
                &format!("The earlier database's import could not be recorded: {cause}"),
            );
        }
    }
}

/// One legacy game row as a stored game, its columns converted to text, numbers and flags.
fn legacy_game(row: &[SqlValue]) -> Value {
    let value = |index: usize| sql_json(row[index].clone());
    let optional_number = |index: usize| match &row[index] {
        SqlValue::Null => Value::Null,
        other => number_json(js::to_number(Some(&sql_json(other.clone())))),
    };
    let optional_text = |index: usize| match &row[index] {
        SqlValue::Null => Value::Null,
        other => json!(js::to_string(Some(&sql_json(other.clone())))),
    };
    let text = |index: usize| json!(js::to_string(Some(&value(index))));
    let raw = |index: usize| match &row[index] {
        SqlValue::Null => Value::Null,
        other => sql_json(other.clone()),
    };
    json!({
        "id": text(0),
        "account": text(1),
        "createdAt": number_json(js::to_number(Some(&value(2)))),
        "lastMoveAt": number_json(js::to_number(Some(&value(2)))),
        "rated": json!(!js::falsy(Some(&value(3)))),
        "speed": text(4),
        "perf": text(5),
        "status": text(6),
        "winner": raw(7),
        "color": raw(8),
        "opponent": text(9),
        "opponentRating": optional_number(10),
        "playerRating": optional_number(11),
        "ratingDiff": optional_number(12),
        "opening": optional_text(13),
        "moves": text(14),
    })
}

/// A live game is kept as pending (only for a tracked account), any other replaces
/// the stored game.
fn insert_game(rows: &mut GameRows<'_>, db: &Connection, game: &ImportGame) -> Result<()> {
    if game.in_progress() {
        if let Some(account) = &game.view.account.0 {
            keep_pending(db, account, game.view.id.as_ref().unwrap_or(&Value::Null))?;
        }
        return Ok(());
    }
    if importable(&game.saved) {
        rows.write(&game.saved, None)?;
    }
    Ok(())
}

/// A backup game the library can read back: its `LichessGame` fields with their types, and
/// whole-number times and ratings. Read only to check its shape.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code, reason = "each field is read only to check its shape")]
struct Importable {
    id: String,
    account: String,
    speed: String,
    perf: String,
    status: String,
    opponent: String,
    moves: String,
    #[serde(default)]
    opening: Option<String>,
    #[serde(default)]
    pgn: Option<String>,
    created_at: Whole,
    last_move_at: Whole,
    #[serde(default)]
    opponent_rating: Option<Whole>,
    #[serde(default)]
    player_rating: Option<Whole>,
    #[serde(default)]
    rating_diff: Option<Whole>,
    rated: bool,
    color: Side,
    #[serde(default)]
    winner: Option<Side>,
}

/// A finite whole number, sent with or without a fraction.
struct Whole;

impl<'de> Deserialize<'de> for Whole {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let number = f64::deserialize(deserializer)?;
        if number.is_finite() && number.fract() == 0.0 {
            Ok(Whole)
        } else {
            Err(serde::de::Error::custom("not a whole number"))
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Side {
    White,
    Black,
}

/// Whether a backup game is [`Importable`]: SQLite keeps a mistyped value as written, and one
/// such row failed every game page.
fn importable(game: &Value) -> bool {
    object::<Importable>(game).is_some()
}

/// What a backup's settings say of an older board: a preset plus two square colors instead of
/// a board theme.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct OlderBoard {
    /// Absent or null: none chosen.
    board_theme: Option<IgnoredAny>,
    board_preset: Loose<String>,
}

/// A backup's settings over the defaults, with the older forms converted.
pub fn backup_settings(stored: &Map<String, Value>) -> Settings {
    let mut stored = stored.clone();
    let older = OlderBoard::deserialize(&stored).unwrap_or_default();
    if older.board_theme.is_none() && older.board_preset.0.as_deref() == Some("chess.com") {
        stored.insert("boardTheme".into(), json!("green"));
    }
    settings_from_stored(&stored)
}

/// A number as JSON; NaN and infinities become null.
fn number_json(number: f64) -> Value {
    serde_json::Number::from_f64(number).map_or(Value::Null, Value::Number)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The values each field of a recorded document is given in turn.
    fn odd_values() -> Vec<Value> {
        vec![
            json!(null),
            json!(true),
            json!(false),
            json!(0),
            json!(7),
            json!(-3),
            json!(2.5),
            json!(3.0),
            json!(1e300),
            json!(u64::MAX),
            json!(""),
            json!("  "),
            json!("7"),
            json!("white"),
            json!("black"),
            json!("chess.com"),
            json!("started"),
            json!("mate"),
            json!([]),
            json!(["white"]),
            json!([1, 2]),
            json!({}),
            json!({ "username": "Alice" }),
        ]
    }

    /// `recorded`, then each of its keys removed and given each odd value, then other shapes.
    fn variants(recorded: &Value) -> Vec<Value> {
        let mut cases = vec![recorded.clone()];
        let keys: Vec<String> = recorded
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect();
        for key in keys {
            let mut missing = recorded.clone();
            missing.as_object_mut().unwrap().remove(&key);
            cases.push(missing);
            for value in odd_values() {
                let mut changed = recorded.clone();
                changed[&key] = value;
                cases.push(changed);
            }
        }
        cases.extend(odd_values());
        cases.push(json!([recorded.clone()]));
        cases
    }

    /// A game of a backup, as the earlier release saved it (`store_import.rs`'s backup).
    fn saved_game() -> Value {
        json!({
            "id": "Old0001", "account": "Alice", "createdAt": 1, "lastMoveAt": 1, "rated": true,
            "speed": "blitz", "perf": "blitz", "status": "mate", "winner": "white",
            "color": "white", "opponent": "Bob", "opponentRating": 1500, "playerRating": 1490,
            "ratingDiff": 8, "opening": "Sicilian Defense", "moves": "e4 e5", "pgn": "1. e4 e5 *",
        })
    }

    /// The game an earlier database's row is imported as.
    fn legacy_row_game() -> Value {
        legacy_game(&[
            SqlValue::Text("Legacy01".into()),
            SqlValue::Text("Carol".into()),
            SqlValue::Integer(1_700_000_000_000),
            SqlValue::Integer(1),
            SqlValue::Text("blitz".into()),
            SqlValue::Text("blitz".into()),
            SqlValue::Text("started".into()),
            SqlValue::Null,
            SqlValue::Text("black".into()),
            SqlValue::Text("Dave".into()),
            SqlValue::Integer(1500),
            SqlValue::Real(1490.0),
            SqlValue::Null,
            SqlValue::Null,
            SqlValue::Text("e4".into()),
        ])
    }

    /// The `importable` this replaced, which picked each field from the JSON.
    fn importable_by_value(game: &Value) -> bool {
        let text = |key: &str| game.get(key).is_some_and(Value::is_string);
        let optional_text = |key: &str| game.get(key).is_none_or(|v| v.is_null() || v.is_string());
        let whole = |v: &Value| {
            v.as_f64()
                .is_some_and(|n| n.is_finite() && n.fract() == 0.0)
        };
        let optional_whole = |key: &str| game.get(key).is_none_or(|v| v.is_null() || whole(v));
        let side = |v: &Value| matches!(v.as_str(), Some("white" | "black"));
        [
            "id", "account", "speed", "perf", "status", "opponent", "moves",
        ]
        .into_iter()
        .all(text)
            && ["opening", "pgn"].into_iter().all(optional_text)
            && ["createdAt", "lastMoveAt"]
                .into_iter()
                .all(|key| game.get(key).is_some_and(whole))
            && ["opponentRating", "playerRating", "ratingDiff"]
                .into_iter()
                .all(optional_whole)
            && game.get("rated").is_some_and(Value::is_boolean)
            && game.get("color").is_some_and(side)
            && game.get("winner").is_none_or(|v| v.is_null() || side(v))
    }

    /// What the import read of a game before: live, its account, its id, its time (as bits,
    /// so NaN compares equal).
    fn view_by_value(game: &Value) -> (bool, Option<String>, Value, u64) {
        (
            kchess_domain::records::games::is_game_in_progress(game.get("status")),
            game.get("account")
                .and_then(Value::as_str)
                .map(str::to_string),
            game.get("id").unwrap_or(&Value::Null).clone(),
            js::to_number(game.get("createdAt")).to_bits(),
        )
    }

    fn view_by_record(game: &Value) -> (bool, Option<String>, Value, u64) {
        let game = ImportGame::new(game.clone());
        (
            game.in_progress(),
            game.view.account.0.clone(),
            game.view.id.clone().unwrap_or(Value::Null),
            js::to_number(game.view.created_at.as_ref()).to_bits(),
        )
    }

    /// Every game shape reads as the field-by-field reader read it.
    #[test]
    fn saved_games_read_as_before() {
        let mut checked = 0;
        for recorded in [saved_game(), legacy_row_game()] {
            for case in variants(&recorded) {
                assert_eq!(
                    importable(&case),
                    importable_by_value(&case),
                    "importable {case}"
                );
                assert_eq!(view_by_record(&case), view_by_value(&case), "view {case}");
                checked += 1;
            }
        }
        assert!(checked > 700, "{checked}");
        assert!(importable(&saved_game()));
        // An earlier database's live game: kept pending under its text account.
        let legacy = ImportGame::new(legacy_row_game());
        assert!(legacy.in_progress());
        assert_eq!(legacy.view.account.0.as_deref(), Some("Carol"));
    }

    /// What the backup's reader read before: its settings, its accounts (or that they are not a
    /// list) each as the name kept and whether it is connected, and its games (or that they
    /// are not a list).
    type Read = (
        Map<String, Value>,
        std::result::Result<Vec<Option<(String, bool)>>, ()>,
        std::result::Result<Vec<Value>, ()>,
    );

    fn backup_by_value(raw: &Value) -> Read {
        let field = |name: &str| raw.get(name).filter(|value| !value.is_null()).cloned();
        let settings = match field("settings") {
            Some(Value::Object(map)) => map,
            _ => Map::new(),
        };
        let accounts = field("accounts").unwrap_or_else(|| json!([]));
        let accounts = accounts.as_array().ok_or(()).map(|accounts| {
            accounts
                .iter()
                .map(|account| {
                    let name = account
                        .get("username")
                        .and_then(Value::as_str)
                        .filter(|name| !name.trim().is_empty())?;
                    Some((name.to_string(), !js::falsy(account.get("connected"))))
                })
                .collect()
        });
        let games = match field("games") {
            None => Ok(Vec::new()),
            Some(Value::Array(items)) => Ok(items),
            Some(_) => Err(()),
        };
        (settings, accounts, games)
    }

    fn backup_by_record(raw: &Value) -> Read {
        let backup: Backup = into_object(raw.clone()).unwrap_or_default();
        let accounts = match backup.accounts {
            None => Ok(Vec::new()),
            Some(Listed::List(accounts)) => Ok(accounts
                .into_iter()
                .map(|account| {
                    let account = account.0?;
                    let name = account.username.0.filter(|name| !name.trim().is_empty())?;
                    Some((name, !js::falsy(account.connected.as_ref())))
                })
                .collect()),
            Some(Listed::Other) => Err(()),
        };
        let games = match backup.games {
            None => Ok(Vec::new()),
            Some(Listed::List(games)) => Ok(games),
            Some(Listed::Other) => Err(()),
        };
        (backup.settings.0.unwrap_or_default(), accounts, games)
    }

    /// The backup `store_import.rs` imports, with each key removed or given odd shapes, and its
    /// accounts likewise, reads as it did.
    #[test]
    fn backups_read_as_before() {
        let account = json!({ "username": "Alice", "connected": true });
        let recorded = json!({
            "settings": { "appearance": "dark", "boardPreset": "chess.com", "soundVolume": 80 },
            "accounts": [account, { "username": "Bob", "connected": false }],
            "games": [saved_game()],
        });
        let mut cases = variants(&recorded);
        for account in variants(&account) {
            cases.push(json!({ "accounts": [account] }));
        }
        for case in &cases {
            assert_eq!(backup_by_record(case), backup_by_value(case), "{case}");
        }
        let (settings, accounts, games) = backup_by_record(&recorded);
        assert_eq!(settings["appearance"], "dark");
        assert_eq!(
            accounts,
            Ok(vec![
                Some(("Alice".into(), true)),
                Some(("Bob".into(), false))
            ])
        );
        assert_eq!(games.map(|games| games.len()), Ok(1));
    }

    /// The token backup is read as an object of tokens, or refused, as before.
    #[test]
    fn token_backups_read_as_before() {
        let recorded = json!({ "Alice": "c2VhbGVk", "Bob": null });
        for case in variants(&recorded) {
            let by_record: Option<Map<String, Value>> = serde_json::from_value(case.clone()).ok();
            assert_eq!(by_record.as_ref(), case.as_object(), "{case}");
        }
    }

    /// The settings `backup_settings` this replaced, which picked the older board's keys.
    fn backup_settings_by_value(stored: &Map<String, Value>) -> Settings {
        let mut stored = stored.clone();
        if stored.get("boardTheme").is_none_or(Value::is_null)
            && stored.get("boardPreset").and_then(Value::as_str) == Some("chess.com")
        {
            stored.insert("boardTheme".into(), json!("green"));
        }
        settings_from_stored(&stored)
    }

    #[test]
    fn an_older_board_reads_as_before() {
        let recorded =
            json!({ "boardPreset": "chess.com", "boardTheme": null, "appearance": "dark" });
        for case in variants(&recorded) {
            let Value::Object(stored) = &case else {
                continue;
            };
            assert_eq!(
                backup_settings(stored),
                backup_settings_by_value(stored),
                "{case}"
            );
        }
        let Value::Object(older) = recorded else {
            unreachable!()
        };
        assert_eq!(
            serde_json::to_value(backup_settings(&older)).unwrap()["boardTheme"],
            "green"
        );
    }
}
