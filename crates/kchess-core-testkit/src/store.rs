//! A temporary profile's `kchess.db` driven through the store's typed calls. The fixture's own
//! duties are here too: the one-time import of an earlier profile runs before each call, its plaintext tokens are encrypted with the fake secret store, and login
//! and token calls check the OS encryption and the logout race. The fake store "encrypts" by
//! prefixing `enc:`, so a test can see the stored ciphertext without a keychain.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use kchess_contracts::CoreError;
use kchess_contracts::check::{Username, check};
use kchess_contracts::types::{GamePageQuery, InsightsQuery, Settings};
use kchess_core_base::host::Config;
use kchess_core_store::store::{Database, StoreContext, games, import};
use rusqlite::Connection;
use rusqlite::types::ValueRef;
use serde::Serialize;
use serde_json::{Map, Value, json};
use tempfile::TempDir;

use crate::host::Recording;

pub const ENCRYPTED_PREFIX: &str = "enc:";

/// What the fake secret store answers: whether encryption is available, and whether stored
/// ciphertext can be decrypted (a locked keychain cannot).
#[derive(Clone, Copy, Debug)]
pub struct Secrets {
    pub available: bool,
    pub decrypts: bool,
}

impl Secrets {
    pub const ON: Secrets = Secrets {
        available: true,
        decrypts: true,
    };
    pub const OFF: Secrets = Secrets {
        available: false,
        decrypts: false,
    };
}

/// One profile: its directory (kept until the value drops), the database, and the fake secrets.
pub struct Store {
    dir: TempDir,
    legacy: Option<PathBuf>,
    pub host: Arc<Recording>,
    pub db: Database,
    pub secrets: Secrets,
    /// Whether this start sealed the earlier database's waiting logins (once per start).
    sealed: std::sync::atomic::AtomicBool,
}

/// A fresh profile on a temporary directory, with OS encryption available.
pub fn profile() -> Store {
    Store::new(None, Secrets::ON)
}

impl Store {
    /// A profile over `legacy` (an earlier release's `kchess.db`, imported once when present).
    pub fn new(legacy: Option<PathBuf>, secrets: Secrets) -> Store {
        let dir = tempfile::tempdir().expect("temporary profile");
        Store::in_dir(dir, legacy, secrets)
    }

    /// A profile in an existing directory, so a test can reopen the same database.
    pub fn in_dir(dir: TempDir, legacy: Option<PathBuf>, secrets: Secrets) -> Store {
        let host = Arc::new(Recording::default());
        let db = Database::new(config(dir.path(), legacy.clone()), host.clone());
        Store {
            dir,
            legacy,
            host,
            db,
            secrets,
            sealed: std::sync::atomic::AtomicBool::new(false),
        }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// The host's log lines (for redaction and scope checks).
    pub fn host(&self) -> &Arc<Recording> {
        &self.host
    }

    /// Releases the database file; the next call opens it again.
    pub fn close(&self) {
        self.db.close();
    }

    /// Reopens the same profile with other secrets, as a relaunch with a different keychain.
    pub fn reopen_with(self, secrets: Secrets) -> Store {
        let Store { dir, legacy, .. } = self;
        Store::in_dir(dir, legacy, secrets)
    }

    /// The one-time import, then a read, its answer as the JSON a frontend sees.
    pub fn read<T: Serialize>(
        &self,
        work: impl FnOnce(&StoreContext) -> Result<T, CoreError>,
    ) -> Result<Value, CoreError> {
        self.migrate();
        self.db.read(work).and_then(games::as_json)
    }

    /// The one-time import, then a write, its answer as the JSON a frontend sees.
    pub fn write<T: Serialize>(
        &self,
        work: impl FnOnce(&StoreContext) -> Result<T, CoreError>,
    ) -> Result<Value, CoreError> {
        self.migrate();
        self.db.write(work).and_then(games::as_json)
    }

    /// A read straight to the database. `read` runs the one-time import first, a write that
    /// clears the cache on every call; the app imports once, so cache tests must skip it.
    pub fn read_direct<T: Serialize>(
        &self,
        work: impl FnOnce(&StoreContext) -> Result<T, CoreError>,
    ) -> Result<Value, CoreError> {
        self.db.read(work).and_then(games::as_json)
    }

    /// A write straight to the database, as `read_direct`.
    pub fn write_direct<T: Serialize>(
        &self,
        work: impl FnOnce(&StoreContext) -> Result<T, CoreError>,
    ) -> Result<Value, CoreError> {
        self.db.write(work).and_then(games::as_json)
    }

    /// The one-time import, then the sealing of its waiting logins, as the facade's `Migration`
    /// runs them: each is stored encrypted with the fake secret store, its account reconnected,
    /// and its plaintext removed. Without encryption they wait.
    fn migrate(&self) {
        if self.db.write(import::migrate).is_err()
            || self.sealed.swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            return;
        }
        let Ok(logins) = self.db.write(import::due_legacy_logins) else {
            return;
        };
        let mut done = logins.done;
        if self.secrets.available {
            for entry in logins.due {
                let Some(account) = entry.account else {
                    continue;
                };
                let sealed = encrypt(&entry.token);
                if self
                    .db
                    .write(|c| import::restore_legacy_login(c.db, &account, &sealed))
                    .is_ok()
                {
                    done.push(Some(account));
                }
            }
        }
        if done.is_empty() {
            return;
        }
        if let Ok(true) = self.db.read(|c| import::scrub_legacy_tokens(c, &done)) {
            let _ = self.db.write(|c| import::forget_legacy_logins(c.db, &done));
        }
    }

    /// Stores a login with its token and connected account, unless a logout ran since.
    pub fn save_login(
        &self,
        username: &str,
        token: &str,
        still_current: bool,
    ) -> Result<Value, String> {
        if !self.secrets.available {
            return Err("OS credential encryption is unavailable.".to_string());
        }
        let name = username.trim();
        check_username(name)?;
        self.migrate();
        if !still_current {
            return Err("Login was cancelled by logout.".to_string());
        }
        let sealed = encrypt(token);
        self.write(|c| games::save_login(c.db, name, &sealed))
            .map_err(|cause| cause.message)
    }

    /// The stored token of an account, decrypted; `None` when none is stored, encryption is off,
    /// or the ciphertext cannot be read.
    pub fn token(&self, username: &str) -> Option<String> {
        self.migrate();
        let encrypted = self
            .db
            .read(|c| games::token_ciphertext(c.db, username))
            .ok()??;
        if !self.secrets.available || !self.secrets.decrypts {
            return None;
        }
        encrypted.strip_prefix(ENCRYPTED_PREFIX).map(str::to_string)
    }

    /// Runs a query on the profile's database file with no parameters: each row is an object
    /// keyed by column name.
    pub fn rows(&self, sql: &str) -> Vec<Value> {
        self.rows_with(sql, &[])
    }

    /// `rows` with text parameters.
    pub fn rows_with(&self, sql: &str, params: &[&str]) -> Vec<Value> {
        let connection = self.connection();
        let mut statement = connection.prepare(sql).expect("query compiles");
        let names: Vec<String> = statement.column_names().map(str::to_string).collect();
        let mut rows = statement
            .query(rusqlite::params_from_iter(params.iter().copied()))
            .expect("query runs");
        let mut out = Vec::new();
        while let Some(row) = rows.next().expect("row") {
            let mut object = Map::new();
            for (index, name) in names.iter().enumerate() {
                let value = match row.get_ref(index).expect("column") {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(number) => json!(number),
                    ValueRef::Real(number) => json!(number),
                    ValueRef::Text(text) => json!(String::from_utf8_lossy(text)),
                    ValueRef::Blob(_) => Value::Null,
                };
                object.insert(name.clone(), value);
            }
            out.push(Value::Object(object));
        }
        out
    }

    /// Runs statements that seed rows (the earlier release's writes) on the profile's database.
    pub fn exec(&self, sql: &str) {
        self.connection()
            .execute_batch(sql)
            .unwrap_or_else(|cause| panic!("seeding failed: {cause}"));
    }

    /// Another connection to the profile's file; WAL lets it read and write beside the core's.
    fn connection(&self) -> Connection {
        // Opening (and migrating) the file through the core comes first, so the second connection
        // finds the schema in place.
        self.db.read(|_| Ok(())).expect("the database opens");
        Connection::open(self.dir.path().join("kchess.db")).expect("the database file opens")
    }
}

/// A JSON array argument.
pub fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).expect("an array")
}

/// Settings as the facade reads them from a frontend.
pub fn parse_settings(value: Value) -> Result<Settings, CoreError> {
    check::<Settings>(value)
        .map_err(|cause| CoreError::new(kchess_contracts::said::Said::data(cause)))
}

fn config(dir: &Path, legacy: Option<PathBuf>) -> Config {
    let mut config = Config::new(dir.to_path_buf());
    config.legacy_database_path = legacy;
    config
}

/// The fake encryption of a token.
pub fn encrypt(plain: &str) -> String {
    format!("{ENCRYPTED_PREFIX}{plain}")
}

/// The facade's username check.
pub fn check_username(name: &str) -> Result<(), String> {
    check::<Username>(Value::String(name.into())).map(|_| ())
}

/// The facade's check of a page query.
pub fn check_page_query(query: &Value) -> Result<GamePageQuery, String> {
    check::<GamePageQuery>(query.clone())
}

/// An insights query as the facade checks it.
pub fn insights_query(query: &Value) -> InsightsQuery {
    check::<InsightsQuery>(query.clone()).expect("an insights query")
}

/// A page of the game library as the facade answers `gamePage`, the query checked first.
pub fn game_page(c: &StoreContext, query: &Value) -> Result<Value, CoreError> {
    let query = check_page_query(query)
        .map_err(|cause| CoreError::new(kchess_contracts::said::Said::data(cause)))?;
    Ok(serde_json::to_value(games::game_page(c, &query)?).expect("a page"))
}

/// A played game: an ordinary blitz win as White against Bob. `overrides` replace fields; a
/// `null` removes the field.
pub fn game(id: &str, overrides: &[(&str, Value)]) -> Value {
    let mut game = json!({
        "id": id,
        "account": "Alice",
        "createdAt": 1_000,
        "lastMoveAt": 1_000,
        "rated": true,
        "speed": "blitz",
        "perf": "blitz",
        "status": "mate",
        "winner": "white",
        "color": "white",
        "opponent": "Bob",
        "opponentRating": 1500,
        "playerRating": 1520,
        "ratingDiff": 12,
        "moves": "e2e4 e7e5",
    });
    for (key, value) in overrides {
        let object = game.as_object_mut().expect("a game is an object");
        if value.is_null() {
            object.remove(*key);
        } else {
            object.insert((*key).to_string(), value.clone());
        }
    }
    game
}

/// A game dated 2026-10-01 (UTC), with a `pgn` and no
/// opponent rating. `overrides` behave as in `game`.
pub fn library_game(id: &str, overrides: &[(&str, Value)]) -> Value {
    let mut game = game(id, &[]);
    let object = game.as_object_mut().expect("a game is an object");
    object.remove("opponentRating");
    let base = json!({
        "createdAt": 1_790_812_800_000_i64,
        "lastMoveAt": 1_790_812_800_000_i64,
        "playerRating": 1500,
        "ratingDiff": 8,
        "moves": "e4 e5",
        "pgn": "1. e4 e5 *",
    });
    for (key, value) in base.as_object().expect("base fields") {
        object.insert(key.clone(), value.clone());
    }
    for (key, value) in overrides {
        if value.is_null() {
            object.remove(*key);
        } else {
            object.insert((*key).to_string(), value.clone());
        }
    }
    game
}

/// `value` with whole-number floats written as integers: `1508.0` and
/// `1508` are the same number, which `serde_json::Value` equality would tell apart.
pub fn canonical(value: &Value) -> Value {
    match value {
        Value::Number(number) => match number.as_f64() {
            Some(float) if float.fract() == 0.0 && number.is_f64() => json!(float as i64),
            _ => value.clone(),
        },
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, inner)| (key.clone(), canonical(inner)))
                .collect(),
        ),
        _ => value.clone(),
    }
}
