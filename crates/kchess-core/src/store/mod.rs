//! KChess's main database (`kchess.db`), the storage the services share. The Rust core is its
//! only owner: one connection, opened and migrated on first use. Callers run the storage
//! functions of the modules below through [`Database::read`] and [`Database::write`].

pub mod ai;
pub mod chesscom;
pub mod documents;
pub mod engine_provider;
pub mod games;
pub mod import;
pub mod insights;
pub mod json_codec;
pub mod library;
pub mod library_import;
pub mod lookups;
pub mod migrations;
pub mod notifications;
pub mod own_games;
pub mod reviews;
pub mod runs;
pub mod sql;
pub mod studies;
pub mod usage;
pub mod view_preferences;
pub mod voice_log;

use kchess_contracts::types::Library;
use rusqlite::Connection;
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use shakmaty::Chess;
use shakmaty_syzygy::Tablebase;

use crate::host::{Config, Host};
use crate::tasks::lock;
use kchess_contracts::error::Result;
use kchess_contracts::types::{GameLibraryOverview, InsightsReport};
use sql::{Lane, LaneMessages, Sql as _};

/// Reads kept until the tables they were read from change: the synced games' filtered page counts,
/// overview and storage (a count is a full scan of the filter's index, the storage reads every
/// game's row), the library snapshot, which decodes every study and replays every played game
/// (`library_import::cached_library`), and Insights reports, which replay up to 2,000 games.
///
/// The connection tells [`StoreCache::watch`] of every row it changes, so a write to the settings
/// keeps the library, and a played game's move keeps the synced games' totals; it empties a table
/// row by row too, naming each (`watch`). Any change it is still not told of counts in the
/// connection's `total_changes`, and makes every kept read stale. Each connection opened
/// starts a new count, so nothing read on an earlier one is taken for a read on it. A change made
/// outside this connection (another process writing `kchess.db`) is not seen, as before any read
/// was kept.
#[derive(Default)]
pub struct StoreCache {
    changes: Arc<Changes>,
    games: Mutex<Option<(Stamp, GameTotals)>>,
    library: Mutex<Option<(Stamp, Arc<Library>)>>,
    insights: Mutex<Vec<KeptInsights>>,
}

/// An Insights report, with what it was made from: its tables' changes, its filter (and the
/// tablebases and time zone it was read with), and the time it holds until, when the oldest game
/// in its period leaves it.
struct KeptInsights {
    stamp: Stamp,
    key: String,
    /// The tablebases the report was made with, whose address is in its key: held, if only
    /// weakly, so tables opened later (after a download) cannot be given the same address.
    _tables: Option<Weak<Tablebase<Chess>>>,
    made_at: f64,
    until: f64,
    report: InsightsReport,
}

/// When an Insights report's games and reviews were read (`StoreCache::insights_stamp`).
#[derive(Clone, Copy)]
pub struct InsightsStamp(Stamp);

/// The most Insights reports kept: one for each filter recently shown.
const INSIGHTS_KEPT: usize = 16;

/// What the synced games' reads keep.
#[derive(Default)]
struct GameTotals {
    counts: HashMap<String, i64>,
    overview: Option<GameLibraryOverview>,
    storage: Option<Vec<(String, i64, i64)>>,
}

/// The tables a kept read comes from.
#[derive(Clone, Copy)]
enum Area {
    /// `games` and `accounts`.
    Games,
    /// `archived_games`, `studies` and every document but the view preferences.
    Library,
    /// `games`, `accounts`, `reviews` and `game_reviews`.
    Insights,
}

/// The changes the connection has told of since it opened.
#[derive(Default)]
struct Changes {
    /// The connections watched so far: the one counting now is the last.
    opened: AtomicU64,
    /// Every row told of: whatever `total_changes` counts beyond them, nobody was told of.
    told: AtomicU64,
    games: AtomicU64,
    library: AtomicU64,
    reviews: AtomicU64,
    /// The documents written since the library last looked: only some are the library's.
    documents: Mutex<Vec<i64>>,
    /// The tables changed since the last write ended (`Database::announce`).
    touched: Mutex<std::collections::BTreeSet<String>>,
}

/// When a kept read was made: the connection it was read on, its area's changes then, and the
/// changes nobody was told of.
type Stamp = (u64, u64, u64);

/// The most written documents remembered before the library counts as changed.
const DOCUMENTS_KEPT: usize = 64;

impl Changes {
    fn told(&self, action: rusqlite::hooks::Action, table: &str, rowid: i64) {
        self.told.fetch_add(1, Ordering::Relaxed);
        {
            let mut touched = lock(&self.touched);
            if !touched.contains(table) {
                touched.insert(table.to_string());
            }
        }
        match table {
            "games" | "accounts" => {
                self.games.fetch_add(1, Ordering::Relaxed);
            }
            "documents" if action != rusqlite::hooks::Action::SQLITE_DELETE => {
                let mut documents = lock(&self.documents);
                if documents.len() < DOCUMENTS_KEPT {
                    documents.push(rowid);
                } else {
                    self.library.fetch_add(1, Ordering::Relaxed);
                }
            }
            "documents" | "archived_games" | "studies" | "study_chapters" => {
                self.library.fetch_add(1, Ordering::Relaxed);
            }
            "reviews" | "game_reviews" => {
                self.reviews.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
    }

    fn stamp(&self, db: &Connection, area: Area) -> Stamp {
        let changes = match area {
            Area::Games => self.games.load(Ordering::Relaxed),
            Area::Library => {
                self.settle_documents(db);
                self.library.load(Ordering::Relaxed)
            }
            Area::Insights => self
                .games
                .load(Ordering::Relaxed)
                .wrapping_add(self.reviews.load(Ordering::Relaxed)),
        };
        let untold = db
            .total_changes()
            .wrapping_sub(self.told.load(Ordering::Relaxed));
        (self.opened.load(Ordering::Relaxed), changes, untold)
    }

    /// Counts the library as changed when a document written since is any but the view
    /// preferences, or can no longer be read.
    fn settle_documents(&self, db: &Connection) {
        let written = std::mem::take(&mut *lock(&self.documents));
        let library = written.iter().any(|rowid| {
            db.query_row(
                "SELECT key = ?2 FROM documents WHERE rowid = ?1",
                rusqlite::params![rowid, view_preferences::VIEW_PREFERENCES],
                |row| row.get::<_, bool>(0),
            ) != Ok(true)
        });
        if library {
            self.library.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl StoreCache {
    /// Tells this cache of every row `db` changes from now on.
    pub fn watch(&self, db: &mut Connection) -> Result<()> {
        self.changes.opened.fetch_add(1, Ordering::Relaxed);
        let changes = Arc::clone(&self.changes);
        db.update_hook(Some(move |action, _: &str, table: &str, rowid| {
            changes.told(action, table, rowid);
        }))
        .sql()?;
        // SQLite empties a table by dropping its pages, naming no row to the hook, unless the
        // delete is answered `Ignore` here; then it deletes row by row, naming each. A `DROP`
        // asks to delete from SQLite's own table and from the table it drops, and does nothing
        // when either is ignored: those are allowed.
        let mut dropping = None::<String>;
        db.authorizer(Some(move |context: rusqlite::hooks::AuthContext<'_>| {
            use rusqlite::hooks::{AuthAction, Authorization};
            match context.action {
                AuthAction::DropTable { table_name }
                | AuthAction::DropTempTable { table_name }
                | AuthAction::DropView {
                    view_name: table_name,
                }
                | AuthAction::DropTempView {
                    view_name: table_name,
                } => {
                    dropping = Some(table_name.to_string());
                    Authorization::Allow
                }
                AuthAction::Delete { table_name }
                    if dropping.as_deref() == Some(table_name)
                        || table_name.starts_with("sqlite_") =>
                {
                    dropping = None;
                    Authorization::Allow
                }
                AuthAction::Delete { .. } => Authorization::Ignore,
                _ => Authorization::Allow,
            }
        }))
        .sql()
    }

    fn games<T>(&self, db: &Connection, work: impl FnOnce(&mut GameTotals) -> T) -> T {
        let stamp = self.changes.stamp(db, Area::Games);
        let mut games = lock(&self.games);
        let kept = games.get_or_insert_with(|| (stamp, GameTotals::default()));
        if kept.0 != stamp {
            *kept = (stamp, GameTotals::default());
        }
        work(&mut kept.1)
    }

    pub fn count(&self, db: &Connection, key: &str) -> Option<i64> {
        self.games(db, |games| games.counts.get(key).copied())
    }

    pub fn remember_count(&self, db: &Connection, key: String, total: i64) {
        self.games(db, |games| {
            if games.counts.len() >= 128 {
                games.counts.clear();
            }
            games.counts.insert(key, total);
        });
    }

    pub fn overview(&self, db: &Connection) -> Option<GameLibraryOverview> {
        self.games(db, |games| games.overview.clone())
    }

    pub fn remember_overview(&self, db: &Connection, overview: &GameLibraryOverview) {
        self.games(db, |games| games.overview = Some(overview.clone()));
    }

    /// Each account's games and the bytes they take.
    pub fn storage(&self, db: &Connection) -> Option<Vec<(String, i64, i64)>> {
        self.games(db, |games| games.storage.clone())
    }

    pub fn remember_storage(&self, db: &Connection, rows: &[(String, i64, i64)]) {
        self.games(db, |games| games.storage = Some(rows.to_vec()));
    }

    /// The library snapshot, if none of its tables changed since it was read.
    pub fn library(&self, db: &Connection) -> Option<Arc<Library>> {
        let stamp = self.changes.stamp(db, Area::Library);
        let library = lock(&self.library);
        let (read_at, snapshot) = library.as_ref()?;
        (*read_at == stamp).then(|| Arc::clone(snapshot))
    }

    pub fn remember_library(&self, db: &Connection, snapshot: Arc<Library>) {
        let stamp = self.changes.stamp(db, Area::Library);
        *lock(&self.library) = Some((stamp, snapshot));
    }

    /// The Insights report for `key` made before `now`, if its tables have not changed since and
    /// no game in its period has left it.
    pub fn insights(&self, db: &Connection, key: &str, now: f64) -> Option<InsightsReport> {
        let stamp = self.changes.stamp(db, Area::Insights);
        let mut kept = lock(&self.insights);
        kept.retain(|report| report.stamp == stamp);
        kept.iter()
            .find(|report| report.key == key && report.made_at <= now && now < report.until)
            .map(|report| report.report.clone())
    }

    /// What an Insights report read now is made from: given back with it to `remember_insights`,
    /// so a write made while the report was worked out makes it stale.
    pub fn insights_stamp(&self, db: &Connection) -> InsightsStamp {
        InsightsStamp(self.changes.stamp(db, Area::Insights))
    }

    /// Keeps `report`, read at `stamp` and `now` for `key` with `tables`, until `until`.
    pub fn remember_insights(
        &self,
        stamp: InsightsStamp,
        key: String,
        tables: Option<&Arc<Tablebase<Chess>>>,
        now: f64,
        until: f64,
        report: &InsightsReport,
    ) {
        let InsightsStamp(stamp) = stamp;
        let mut kept = lock(&self.insights);
        kept.retain(|report| report.key != key);
        if kept.len() >= INSIGHTS_KEPT {
            kept.remove(0);
        }
        kept.push(KeptInsights {
            stamp,
            key,
            _tables: tables.map(Arc::downgrade),
            made_at: now,
            until,
            report: report.clone(),
        });
    }

    /// The kept count, as it was kept, for the tests that close the database.
    #[cfg(test)]
    fn kept_count(&self, key: &str) -> Option<i64> {
        lock(&self.games).as_ref()?.1.counts.get(key).copied()
    }

    /// Forgets every kept read: a connection opened afresh counts its changes from zero again.
    pub fn clear(&self) {
        *lock(&self.library) = None;
        *lock(&self.games) = None;
        lock(&self.insights).clear();
    }
}

/// `kchess.db` as the core shares it: one connection on one [`Lane`], so there is never a second
/// copy of the database. Its caches keep each read until a table it came from changes
/// ([`StoreCache`]), whichever call changed it. A write that changed the player's own games says so to whoever
/// follows them (`own_games_changes`).
pub struct Database {
    lane: Arc<Lane>,
    host: Arc<dyn Host>,
    config: Config,
    cache: Arc<StoreCache>,
    own_games: tokio::sync::watch::Sender<u64>,
}

/// Whether a call may change what the caches were computed from.
#[derive(Clone, Copy)]
enum Access {
    Read,
    /// A write; `announce` when no client's call made it (a background job's), so the store
    /// tells every window what it changed. A client's call reports its own (`#[writes(..)]`).
    Write {
        announce: bool,
    },
}

impl Access {
    /// A write made from here: announced unless a client's call runs on this task.
    fn write() -> Access {
        Access::Write {
            announce: crate::connection::current().is_none(),
        }
    }
}

/// Where a table's rows show, so a write no call reported is announced to the windows showing it.
/// Every table is named here (`every_table_says_where_it_shows`): a new one decides.
pub(crate) fn shown_in(table: &str) -> Shown {
    use kchess_contracts::types::ProfileArea::*;
    Shown::In(match table {
        "accounts" | "tokens" | "chesscom_accounts" | "dismissed_friends" => Accounts,
        "games" | "chesscom_archives" | "reviews" | "game_reviews" => LichessGames,
        "archived_games" => PlayedGames,
        "studies" | "study_chapters" => Studies,
        "puzzles" | "puzzle_meta" | "runs" => Puzzles,
        "settings" => DesktopSettings,
        "usage" => Usage,
        "voice_log" => VoiceHistory,
        // Keyed documents of many areas: their writers report which.
        "documents" => return Shown::ByWriter,
        // Caches and bookkeeping no window shows.
        "api_cache"
        | "position_lookups"
        | "pending_game_sync"
        | "lichess_review_checks"
        | "legacy_import"
        | "legacy_logins" => return Shown::Nowhere,
        _ => return Shown::Unknown,
    })
}

/// Where a table's rows show (`shown_in`).
#[derive(Debug, PartialEq)]
pub(crate) enum Shown {
    In(kchess_contracts::types::ProfileArea),
    ByWriter,
    Nowhere,
    Unknown,
}

impl Database {
    pub fn new(config: Config, host: Arc<dyn Host>) -> Database {
        let cache = Arc::new(StoreCache::default());
        let path = config.data_dir.join("kchess.db");
        let opened = Arc::clone(&cache);
        let lane = Lane::new(
            "db",
            LaneMessages {
                closed: "The database is closed.",
                stopped: "Database worker failed.",
            },
            Arc::clone(&host),
            move |host| {
                let mut db = open(&path, host)?;
                opened.clear();
                opened.watch(&mut db)?;
                Ok(db)
            },
        );
        Database {
            lane: Arc::new(lane),
            host,
            config,
            cache,
            own_games: tokio::sync::watch::channel(0).0,
        }
    }

    /// Counts the writes that changed the player's own games (`own_games`): synced games, or a
    /// finished game of Game history.
    pub fn own_games_changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.own_games.subscribe()
    }

    /// Runs a read on this thread. Blocking: never on an async executor thread.
    pub fn read<T>(&self, work: impl FnOnce(&StoreContext) -> Result<T>) -> Result<T> {
        self.here(Access::Read, work)
    }

    /// Runs a write on this thread. Blocking: never on an async executor thread.
    pub fn write<T>(&self, work: impl FnOnce(&StoreContext) -> Result<T>) -> Result<T> {
        self.here(Access::write(), work)
    }

    /// Runs a read on a blocking worker, in turn with every other call.
    #[track_caller]
    pub fn read_async<T, F>(
        self: &Arc<Self>,
        work: F,
    ) -> impl Future<Output = Result<T>> + use<T, F>
    where
        T: Send + 'static,
        F: FnOnce(&StoreContext) -> Result<T> + Send + 'static,
    {
        self.admitted(Access::Read, move || Ok(work))
    }

    /// Runs a write on a blocking worker, in turn with every other call.
    #[track_caller]
    pub fn write_async<T, F>(
        self: &Arc<Self>,
        work: F,
    ) -> impl Future<Output = Result<T>> + use<T, F>
    where
        T: Send + 'static,
        F: FnOnce(&StoreContext) -> Result<T> + Send + 'static,
    {
        self.admitted(Access::write(), move || Ok(work))
    }

    /// Runs the write `prepare` returns once the database admits it. `prepare` runs at admission:
    /// a write wanted only while its caller is still current (a sync a logout ended) checks that
    /// there, after waiting its turn, and fails or skips rather than writing.
    #[track_caller]
    pub fn write_admitted<T, W, P>(
        self: &Arc<Self>,
        prepare: P,
    ) -> impl Future<Output = Result<T>> + use<T, W, P>
    where
        T: Send + 'static,
        W: FnOnce(&StoreContext) -> Result<T> + Send + 'static,
        P: FnOnce() -> Result<W>,
    {
        self.admitted(Access::write(), prepare)
    }

    #[track_caller]
    fn admitted<T, W, P>(
        self: &Arc<Self>,
        access: Access,
        prepare: P,
    ) -> impl Future<Output = Result<T>> + use<T, W, P>
    where
        T: Send + 'static,
        W: FnOnce(&StoreContext) -> Result<T> + Send + 'static,
        P: FnOnce() -> Result<W>,
    {
        let database = Arc::clone(self);
        self.lane.run_admitted(move || {
            let work = prepare()?;
            Ok(move |db: &Connection| database.with_context(access, db, work))
        })
    }

    fn here<T>(&self, access: Access, work: impl FnOnce(&StoreContext) -> Result<T>) -> Result<T> {
        self.lane.run_here(|db| self.with_context(access, db, work))
    }

    fn with_context<T>(
        &self,
        access: Access,
        db: &Connection,
        work: impl FnOnce(&StoreContext) -> Result<T>,
    ) -> Result<T> {
        let ctx = StoreContext {
            db,
            host: self.host.as_ref(),
            config: &self.config,
            cache: &self.cache,
        };
        if matches!(access, Access::Write { .. }) {
            lock(&self.cache.changes.touched).clear();
        }
        let result = work(&ctx);
        if let Access::Write { announce } = access {
            let touched = std::mem::take(&mut *lock(&self.cache.changes.touched));
            if announce {
                self.announce(&touched);
            }
            match own_games::take_changes(db) {
                Ok(true) => self.own_games.send_modify(|count| *count += 1),
                Ok(false) => {}
                Err(cause) => self.host.log(
                    crate::host::Level::Warn,
                    "db",
                    &format!("Changes to your games not counted: {}", cause.message),
                ),
            }
        }
        result
    }

    /// Tells every window of the profile areas a write no client's call made changed: a call
    /// reports its own (`#[writes(..)]`), but a background job's write (the usage counters, an
    /// automatic review) would otherwise leave every live read of them out of date.
    fn announce(&self, touched: &std::collections::BTreeSet<String>) {
        let mut areas = Vec::new();
        for table in touched {
            match shown_in(table) {
                Shown::In(area) if !areas.contains(&area) => areas.push(area),
                Shown::Unknown => self.host.log(
                    crate::host::Level::Warn,
                    "db",
                    &format!("A write to {table}, which shows nowhere known, was not announced"),
                ),
                _ => {}
            }
        }
        if !areas.is_empty() {
            self.host
                .emit(kchess_contracts::events::CoreEvent::ProfileChanged(
                    kchess_contracts::types::ProfileChange {
                        areas,
                        origin: crate::connection::NOBODY,
                    },
                ));
        }
    }

    /// The caches, for a read that finishes its work off the lane (`StoreCache::insights_stamp`).
    pub fn cache(&self) -> &StoreCache {
        &self.cache
    }

    /// Occupies the async execution lane until the permit drops: a test holds the store busy.
    pub async fn hold_execution(&self) -> Result<tokio::sync::OwnedSemaphorePermit> {
        self.lane.hold().await
    }

    /// Refuses queued/new work, drains accepted operations, then releases the file.
    pub async fn close_async(&self) {
        self.lane.close().await;
        self.cache.clear();
    }

    /// Releases the file; the next call opens it again.
    pub fn close(&self) {
        self.cache.clear();
        self.lane.release();
    }
}

/// What a storage function may use: the open database, the host (for logs), the core's
/// configuration (the data directory and an earlier release's database, for the one-time imports)
/// and the caches.
pub struct StoreContext<'a> {
    pub db: &'a Connection,
    pub host: &'a dyn Host,
    pub config: &'a Config,
    pub cache: &'a StoreCache,
}

/// Runs `work` over a fresh, migrated database in memory.
#[cfg(test)]
pub(crate) fn in_memory<T>(work: impl FnOnce(&StoreContext) -> T) -> T {
    let db = Connection::open_in_memory().expect("open");
    migrations::migrate(&db).expect("migrate");
    let config = Config::new(std::path::PathBuf::new());
    let cache = StoreCache::default();
    work(&StoreContext {
        db: &db,
        host: &crate::test_host::QUIET,
        config: &config,
        cache: &cache,
    })
}

/// Open `kchess.db`: WAL, foreign keys, NORMAL sync, memory temp store, a 20 MB
/// cache, migrations, then 0600 permissions.
pub fn open(path: &Path, host: &dyn Host) -> Result<Connection> {
    let db = Connection::open(path)
        .map_err(|e| kchess_contracts::error::CoreError::wrap("Could not open the database", e))?;
    db.execute_batch(
        "PRAGMA busy_timeout = 5000;
         PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA synchronous = NORMAL;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -20000;",
    )
    .sql()?;
    migrations::migrate(&db)?;
    own_games::watch(&db)?;
    restrict_database(path, host, "db");
    Ok(db)
}

/// 0600 for a database and its `-wal` and `-shm` files. Opening in WAL mode creates both before
/// the database is restricted, and SQLite gives them the database's mode as it was then.
#[cfg(unix)]
pub(crate) fn restrict_database(path: &Path, host: &dyn Host, tag: &str) {
    use crate::host::Level;
    use std::os::unix::fs::PermissionsExt;
    let mut files = vec![path.to_path_buf()];
    for suffix in ["-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        files.push(name.into());
    }
    for (index, file) in files.iter().enumerate() {
        match std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600)) {
            Err(cause) if index == 0 || cause.kind() != std::io::ErrorKind::NotFound => {
                host.log(Level::Debug, tag, &format!("chmod failed: {cause}"));
            }
            _ => {}
        }
    }
}

#[cfg(not(unix))]
pub(crate) fn restrict_database(_path: &Path, _host: &dyn Host, _tag: &str) {}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn database() -> (tempfile::TempDir, Arc<Database>) {
        let dir = tempfile::tempdir().expect("profile");
        let database = Arc::new(Database::new(
            Config::new(dir.path().to_path_buf()),
            crate::test_host::TestHost::quiet(),
        ));
        (dir, database)
    }

    /// A background job's write (here the usage counters, flushed on a timer) is announced to
    /// every window: before, a live read of Usage stayed out of date until something else
    /// changed. A client's call reports its own writes, so the store announces none of them.
    #[tokio::test]
    async fn a_write_no_call_made_is_announced_and_a_calls_is_not() {
        let dir = tempfile::tempdir().expect("profile");
        let host = crate::test_host::TestHost::new();
        let database = Arc::new(Database::new(
            Config::new(dir.path().to_path_buf()),
            host.clone(),
        ));
        let changes = || host.named("profile:changed");
        let usage = |account: &str| {
            vec![crate::store::usage::UsageRow {
                account: account.into(),
                kind: "api".into(),
                requests: 1,
                bytes_in: 1,
            }]
        };
        let rows = usage("alice");
        database
            .write_async(move |ctx| usage::flush_usage(ctx.db, &rows))
            .await
            .expect("flushed");
        assert_eq!(
            changes(),
            [serde_json::json!({"areas": ["usage"], "origin": crate::connection::NOBODY})]
        );
        let rows = usage("bob");
        let database_in_call = Arc::clone(&database);
        crate::connection::scope(3, async move {
            database_in_call
                .write_async(move |ctx| usage::flush_usage(ctx.db, &rows))
                .await
        })
        .await
        .expect("flushed in a call");
        assert_eq!(changes().len(), 1, "a call's write is the call's to report");
        // A read announces nothing.
        database
            .read_async(usage::usage_report)
            .await
            .expect("read");
        assert_eq!(changes().len(), 1);
        database.close_async().await;
    }

    /// Every table of a migrated profile says where its rows show, so a write a background job
    /// makes to a new one is announced, or knowingly not.
    #[test]
    fn every_table_says_where_it_shows() {
        let (_dir, database) = database();
        let tables: Vec<String> = database
            .read(|ctx| {
                let mut statement = ctx
                    .db
                    .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
                    .sql()?;
                let names = statement
                    .query_map([], |row| row.get::<_, String>(0))
                    .sql()?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .sql()?;
                Ok(names)
            })
            .expect("tables");
        assert!(tables.contains(&"usage".to_string()), "{tables:?}");
        for table in tables.iter().filter(|table| !table.starts_with("sqlite_")) {
            assert_ne!(super::shown_in(table), super::Shown::Unknown, "{table}");
        }
    }

    fn played_games(database: &Database) -> usize {
        database
            .read(|ctx| library::cached_library(ctx, 0.0))
            .expect("library")
            .games
            .len()
    }

    /// A connection opened again counts its changed rows from zero: the library read on the
    /// one before must not stand for what the file holds now (here, a game another core saved
    /// while this one had let the file go).
    #[test]
    fn a_reopened_connection_reads_the_library_afresh() {
        let (dir, database) = database();
        assert_eq!(played_games(&database), 0);
        database.lane.release();
        let other = Database::new(
            Config::new(dir.path().to_path_buf()),
            crate::test_host::TestHost::quiet(),
        );
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let game = json!({
            "id": "g", "source": "board", "startedAt": 1, "updatedAt": 2, "white": "A",
            "black": "B", "result": "*", "reason": "-", "timeControl": "-",
            "finished": false, "setup": { "variant": "standard", "fen": start },
            "moves": ["e2e4"],
        });
        other
            .write(|ctx| {
                library::write_game(
                    ctx.db,
                    &kchess_domain::library::decode_archived_game(&game).expect("a played game"),
                )
            })
            .expect("save");
        other.close();
        assert_eq!(played_games(&database), 1);
    }

    /// A kept read lasts until a table it came from changes, whichever call changed it: a played
    /// game's move keeps the synced games' totals, a setting keeps the library, and a table of no
    /// kept read emptied at once keeps them all, its rows named one by one.
    #[test]
    fn a_kept_read_lasts_until_a_table_it_came_from_changes() {
        type Change = fn(&StoreContext) -> Result<()>;
        let changes: [(&str, Change, (bool, bool)); 7] = [
            (
                "nothing",
                |ctx| games::load_app_data(ctx.db).map(drop),
                (true, true),
            ),
            (
                "the settings",
                |ctx| games::save_settings(ctx.db, &games::default_settings()).map(drop),
                (true, true),
            ),
            (
                "a view preference",
                |ctx| {
                    view_preferences::set(
                        ctx,
                        &kchess_contracts::types::ViewPreference::BoardSize(Some(1.)),
                    )
                },
                (true, true),
            ),
            (
                "an account",
                |ctx| games::add_account(ctx.db, "Alice", false).map(drop),
                (false, true),
            ),
            (
                "a session",
                |ctx| {
                    library::save_session(
                        ctx.db,
                        kchess_contracts::types::SessionKind::Local,
                        json!({}),
                    )
                },
                (true, false),
            ),
            (
                "a played game",
                |ctx| {
                    let game = json!({
                        "id": "one", "source": "board", "startedAt": 1, "updatedAt": 2,
                        "white": "A", "black": "B", "result": "1-0", "reason": "Checkmate",
                        "timeControl": "-", "finished": true,
                        "moves": ["e2e4", "e7e5", "d1h5", "b8c6", "f1c4", "g8f6", "h5f7"],
                        "setup": { "variant": "standard", "fen": kchess_domain::rules::INITIAL_FEN },
                    });
                    let game = kchess_domain::library::decode_archived_game(&game)
                        .ok_or_else(|| kchess_contracts::error::CoreError::new("not a game"))?;
                    library::write_game(ctx.db, &game)
                },
                (true, false),
            ),
            (
                "a scratch table emptied",
                |ctx| {
                    ctx.db
                        .execute_batch(
                            "CREATE TEMP TABLE IF NOT EXISTS scratch (x);
                             INSERT INTO scratch VALUES (1);
                             DELETE FROM scratch;",
                        )
                        .sql()
                },
                (true, true),
            ),
        ];
        let (_dir, database) = database();
        for (change, write, expected) in changes {
            database
                .read(|ctx| {
                    ctx.cache.remember_count(ctx.db, "all".into(), 3);
                    library::cached_library(ctx, 0.0).map(drop)
                })
                .expect("read");
            database.write(write).expect(change);
            let kept = database
                .read(|ctx| {
                    Ok((
                        ctx.cache.count(ctx.db, "all").is_some(),
                        ctx.cache.library(ctx.db).is_some(),
                    ))
                })
                .expect("read");
            assert_eq!(kept, expected, "after a change to {change}");
        }
    }

    /// An Insights report holds for its filter until its games or reviews change, or time takes
    /// its period's oldest game out of it (or the clock goes back); a setting saved keeps it.
    #[test]
    fn an_insights_report_lasts_until_its_games_reviews_or_period_change() {
        let (_dir, database) = database();
        let report = InsightsReport {
            variants: vec![kchess_domain::variant::Variant::Chess960],
            ..InsightsReport::default()
        };
        let keep = || {
            database
                .read(|ctx| {
                    let stamp = ctx.cache.insights_stamp(ctx.db);
                    ctx.cache
                        .remember_insights(stamp, "alice".into(), None, 100.0, 200.0, &report);
                    Ok(())
                })
                .expect("keep")
        };
        let kept = |key: &str, now: f64| {
            database
                .read(|ctx| Ok(ctx.cache.insights(ctx.db, key, now)))
                .expect("read")
        };
        keep();
        assert_eq!(kept("alice", 150.0), Some(report.clone()));
        assert_eq!(kept("bob", 150.0), None, "another filter");
        assert_eq!(
            kept("alice", 200.0),
            None,
            "its oldest game left the period"
        );
        assert_eq!(kept("alice", 50.0), None, "the clock went back");
        database
            .write(|ctx| games::save_settings(ctx.db, &games::default_settings()).map(drop))
            .expect("settings");
        assert_eq!(
            kept("alice", 150.0),
            Some(report.clone()),
            "a setting keeps it"
        );
        type Change = fn(&StoreContext) -> Result<()>;
        let changes: [(&str, Change); 2] = [
            ("a review", |ctx| {
                ctx.db
                    .execute(
                        "INSERT INTO reviews (key, source, complete, depth, data, summary,
                           updatedAt) VALUES ('r', 'local', 1, 18, '{}', '{}', 1)",
                        [],
                    )
                    .sql()
                    .map(drop)
            }),
            ("a game", |ctx| {
                games::add_account(ctx.db, "Alice", false)?;
                ctx.db
                    .execute(
                        "INSERT INTO games (account, id, createdAt, lastMoveAt, rated, speed, perf,
                           status, color, opponent, moves)
                         VALUES ('Alice', 'g', 1, 1, 1, 'blitz', 'blitz', 'mate', 'white', 'X', '')",
                        [],
                    )
                    .sql()
                    .map(drop)
            }),
        ];
        for (change, write) in changes {
            keep();
            database.write(write).expect(change);
            assert_eq!(kept("alice", 150.0), None, "after {change}");
        }
    }

    /// A failed statement names rows it then takes back, and an emptied table names none unless
    /// told to: counted against each other, the two once left a library with a deleted study.
    #[test]
    fn an_emptied_table_after_a_failed_statement_drops_what_it_kept() {
        let (_dir, database) = database();
        database
            .write(|ctx| {
                let command = kchess_contracts::types::StudyCommand::Save {
                    name: "Study".into(),
                    pgn: "1. e4 *".into(),
                    id: None,
                    chapter_id: None,
                };
                library::run_study_command(ctx.db, command, 0.0, false, None).map(drop)
            })
            .expect("study");
        let studies = |database: &Database| {
            database
                .read(|ctx| library::cached_library(ctx, 0.0).map(|library| library.studies.len()))
                .expect("read")
        };
        assert_eq!(studies(&database), 1);
        database
            .write(|ctx| {
                ctx.db
                    .execute_batch(
                        "CREATE TEMP TABLE once (x UNIQUE); INSERT INTO once VALUES (1);",
                    )
                    .sql()?;
                let refused = ctx.db.execute("INSERT INTO once VALUES (2), (1)", []);
                assert!(refused.is_err(), "the second row is refused");
                ctx.db.execute_batch("DELETE FROM studies").sql()
            })
            .expect("write");
        assert_eq!(studies(&database), 0);
        // Its tables and indexes are still dropped: a drop deletes from SQLite's own table.
        let left: i64 = database
            .write(|ctx| {
                ctx.db
                    .execute_batch(
                        "CREATE TABLE gone (x); CREATE INDEX gone_x ON gone (x);
                         DROP INDEX gone_x; DROP TABLE gone;",
                    )
                    .sql()?;
                ctx.db
                    .query_row(
                        "SELECT COUNT(*) FROM sqlite_schema WHERE name IN ('gone', 'gone_x')",
                        [],
                        |row| row.get(0),
                    )
                    .sql()
            })
            .expect("drop");
        assert_eq!(left, 0);
    }

    #[test]
    fn a_report_read_before_the_database_was_opened_again_is_not_kept() {
        let cache = StoreCache::default();
        let report = InsightsReport::default();
        let mut first = Connection::open_in_memory().expect("open");
        cache.watch(&mut first).expect("watch");
        let stamp = cache.insights_stamp(&first);
        // Opened again while the report was worked out: the new connection has made as many
        // changes as the old one had, none.
        let mut second = Connection::open_in_memory().expect("open");
        cache.clear();
        cache.watch(&mut second).expect("watch");
        cache.remember_insights(stamp, "alice".into(), None, 100.0, 200.0, &report);
        assert_eq!(cache.insights(&second, "alice", 150.0), None);
    }

    #[tokio::test]
    async fn admitted_writes_keep_their_order() {
        let (_dir, database) = database();
        let first = database.write_async(|ctx| games::add_account(ctx.db, "Alice", false));
        let second = database.write_async(|ctx| games::add_account(ctx.db, "Alice", true));
        let (one, two) = tokio::join!(first, second);
        one.expect("first write");
        two.expect("second write");
        let data = database
            .read_async(|ctx| games::load_app_data(ctx.db))
            .await
            .expect("data");
        assert!(data.accounts[0].connected);
        database.close_async().await;
    }

    #[tokio::test]
    async fn a_cache_write_queued_before_logout_does_not_restore_the_account_cache() {
        use crate::lichess::accounts::LichessStore;
        use crate::lichess::adapters::DbLichessStore;

        let (_dir, database) = database();
        let store = DbLichessStore::new(Arc::clone(&database));
        let permit = database.hold_execution().await.expect("hold lane");
        let signed_in = AtomicBool::new(true);
        let current = || signed_in.load(Ordering::SeqCst);
        let profile = json!({ "username": "Alice" });
        let write = store.write_api_cache("alice:profile", &profile, &current);
        tokio::pin!(write);
        assert!(futures_util::poll!(&mut write).is_pending());
        signed_in.store(false, Ordering::SeqCst);
        drop(permit);
        write.await.expect("stale writes are skipped");
        assert!(
            store
                .read_api_cache("alice:profile")
                .await
                .expect("cache")
                .is_none()
        );
        database.close_async().await;
    }

    /// `close` lets the file go and forgets the caches: the next call opens what is on disk now
    /// (here, nothing). `close_async` refuses every later call.
    #[tokio::test]
    async fn closing_lets_the_file_go_and_forgets_the_caches() {
        let (dir, database) = database();
        database
            .write(|ctx| games::add_account(ctx.db, "Alice", false))
            .expect("write");
        database
            .read(|ctx| {
                ctx.cache.remember_count(ctx.db, "all".into(), 3);
                Ok(())
            })
            .expect("read");
        database.close();
        assert_eq!(database.cache.kept_count("all"), None);
        for suffix in ["", "-wal", "-shm"] {
            let file = dir.path().join(format!("kchess.db{suffix}"));
            if file.exists() {
                std::fs::remove_file(file).expect("the released file goes");
            }
        }
        let data = database
            .read(|ctx| games::load_app_data(ctx.db))
            .expect("a fresh file");
        assert!(data.accounts.is_empty(), "{:?}", data.accounts);

        database
            .read(|ctx| {
                ctx.cache.remember_count(ctx.db, "all".into(), 3);
                Ok(())
            })
            .expect("read");
        database.close_async().await;
        assert_eq!(database.cache.kept_count("all"), None);
        let refused = database
            .read_async(|ctx| games::load_app_data(ctx.db))
            .await;
        assert_eq!(
            refused.map(drop).map_err(|cause| cause.message),
            Err("The database is closed.".to_string())
        );
    }

    /// The modules of this crate that stand above the store: the services, and the core that
    /// holds them. The store (and the tablebases it reads Insights' endgames with) names none of
    /// them, so the services can leave this crate for crates of their own above it.
    const SERVICES: [&str; 12] = [
        "ai",
        "chesscom",
        "core",
        "engine",
        "facade",
        "gamedb",
        "leftovers",
        "lichess",
        "puzzles",
        "themes",
        "usage",
        "voice",
    ];

    /// The roots a path in `file` (from `src/`) reaches this crate's modules from: `crate::`, and
    /// the `super::` chain that climbs out of its own module to the crate's root.
    fn roots(file: &std::path::Path) -> Vec<String> {
        let depth = file.components().count() - 1;
        let depth = match file.file_name().and_then(|name| name.to_str()) {
            Some("mod.rs") => depth,
            _ => depth + 1,
        };
        vec!["crate::".to_string(), "super::".repeat(depth)]
    }

    /// The modules a path after a root names: `lichess` in `lichess::watch`, and each first
    /// name in a group, `lichess` and `host` in `{lichess::watch, host::Host}`.
    fn named(rest: &str) -> Vec<String> {
        let rest = rest.trim_start();
        let Some(group) = rest.strip_prefix('{') else {
            let name: String = rest
                .chars()
                .take_while(|c| *c == '_' || c.is_alphanumeric())
                .collect();
            return vec![name];
        };
        let (mut names, mut depth, mut item) = (Vec::new(), 0, String::new());
        for c in group.chars() {
            match c {
                '{' => depth += 1,
                '}' if depth == 0 => break,
                '}' => depth -= 1,
                ',' if depth == 0 => names.push(std::mem::take(&mut item)),
                _ if depth == 0 => item.push(c),
                _ => {}
            }
        }
        names.push(item);
        names
            .iter()
            .map(|item| {
                item.trim()
                    .chars()
                    .take_while(|c| *c == '_' || c.is_alphanumeric())
                    .collect()
            })
            .collect()
    }

    /// Each place in the sources under `folder` (`src/`), up to their test module and outside
    /// line comments, that names one of `SERVICES` (or `crate::Core`, the core's own re-export),
    /// as `path:line`.
    fn naming_a_service(folder: &str) -> Vec<String> {
        naming_a_service_in(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            folder,
        )
    }

    /// `naming_a_service` over the sources under `root`.
    fn naming_a_service_in(root: &std::path::Path, folder: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut folders = vec![root.join(folder)];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).expect("the sources") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("");
                if !name.ends_with(".rs") || name == "tests.rs" {
                    continue;
                }
                let file = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
                let text = std::fs::read_to_string(&path)
                    .expect("a source")
                    .replace("\r\n", "\n");
                let end = ["\n#[cfg(test)]\nmod tests {", "\n#[cfg(test)]\nmod tests;"]
                    .iter()
                    .filter_map(|marker| text.find(marker))
                    .min()
                    .unwrap_or(text.len());
                let code: String = text[..end]
                    .lines()
                    .map(|line| match line.find("//") {
                        Some(at) => &line[..at],
                        None => line,
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                for start in roots(&file) {
                    for (at, _) in code.match_indices(start.as_str()) {
                        // `super::super::` is also found inside `super::super::super::`.
                        if start.starts_with("super") && code[..at].ends_with("super::") {
                            continue;
                        }
                        let rest = &code[at + start.len()..];
                        let core = start == "crate::" && named(rest) == ["Core"];
                        if core
                            || named(rest)
                                .iter()
                                .any(|name| SERVICES.contains(&name.as_str()))
                        {
                            let line = code[..at].matches('\n').count() + 1;
                            // `/` on every platform, so a finding reads the same on Windows.
                            let file: Vec<_> = file
                                .components()
                                .map(|part| part.as_os_str().to_string_lossy())
                                .collect();
                            found.push(format!("{}:{line}", file.join("/")));
                        }
                    }
                }
            }
        }
        found.sort();
        found.dedup();
        found
    }

    /// The scan finds a service named in a group, across lines, by climbing out with `super::`,
    /// and the core's own re-export; and not a module of the store's own named like a service.
    #[test]
    fn a_service_is_found_however_it_is_named() {
        assert_eq!(named(" lichess::watch::alerts"), ["lichess"]);
        assert_eq!(
            named("{\n    host::Host,\n    lichess::{watch, studies},\n}"),
            ["host", "lichess", ""]
        );
        let library = std::path::Path::new("store/library.rs");
        assert_eq!(roots(library), ["crate::", "super::super::"]);
        assert_eq!(
            roots(std::path::Path::new("store/mod.rs")),
            ["crate::", "super::"]
        );
        // `super::usage` in store/library.rs is the store's own `store/usage.rs`.
        assert!(!roots(library).contains(&"super::".to_string()));

        let src = tempfile::tempdir().expect("sources");
        let store = src.path().join("store");
        std::fs::create_dir_all(&store).expect("store");
        let write = |name: &str, text: &str| std::fs::write(store.join(name), text).expect(name);
        write(
            "grouped.rs",
            "use crate::{lichess::watch::alerts, host::Host};\n",
        );
        write(
            "lines.rs",
            "use crate::{\n    host::Host,\n    lichess::watch::alerts,\n};\n",
        );
        write("climbs.rs", "fn f() {\n    super::super::gamedb::x();\n}\n");
        write("core.rs", "fn g(_: &crate::Core) {}\n");
        write(
            "own.rs",
            "use super::usage::UsageRow;\nuse crate::host::Host;\n",
        );
        write(
            "said.rs",
            "// crate::lichess, said in a comment\nfn h() {}\n",
        );
        write(
            "tested.rs",
            "fn i() {}\n\n#[cfg(test)]\nmod tests {\n    use crate::lichess;\n}\n",
        );
        write("mod.rs", "fn j() {\n    super::puzzles::x();\n}\n");
        assert_eq!(
            naming_a_service_in(src.path(), "store"),
            [
                "store/climbs.rs:2",
                "store/core.rs:1",
                "store/grouped.rs:1",
                "store/lines.rs:1",
                "store/mod.rs:2",
            ]
        );
    }

    /// 2026-12-03: the store named Lichess's study and alert code and Your endgames' scan, and
    /// those named the store, so `gamedb`, `lichess`, `puzzles`, `store`, `tablebase` and `usage`
    /// were one cycle of 49,771 lines that no service could leave as a crate of its own.
    #[test]
    fn the_store_and_the_tablebases_name_no_service() {
        assert_eq!(naming_a_service("store"), Vec::<String>::new());
        assert_eq!(naming_a_service("tablebase"), Vec::<String>::new());
    }
}
