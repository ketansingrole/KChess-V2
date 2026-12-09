//! The local game databases (`databases/*.kdb` in the profile), which this service alone owns.
//!
//! Each database is one SQLite file: removing a database removes its file, and an import that
//! fails or is cancelled leaves every database as it was (`import`). Searches read each file
//! through its own read-only lane, so they go on while an import writes. One import (or a
//! download: the broadcast games, `master`, or a player's games, `player`) runs at a time; its progress reaches every window as
//! `gamedb:progress`. One database, "Your games", is kept in step with the player's own games
//! (`own`), rebuilt when no import or download runs.

mod databases;
pub mod deep;
pub mod edit;
mod editing;
pub(crate) mod endgames;
pub(crate) mod event;
pub(crate) mod explore;
pub(crate) mod import;
pub(crate) mod insights;
pub(crate) mod lichess;
pub(crate) mod master;
pub(crate) mod names;
pub mod novelty;
pub(crate) mod opening;
pub mod own;
pub mod player;
mod reading;
mod references;
pub(crate) mod repertoire;
pub(crate) mod report;
mod runs;
pub(crate) mod scan;
#[doc(hidden)]
pub mod schema;
pub(crate) mod search;
pub(crate) mod tcec;
pub(crate) mod tournament;
pub(crate) mod tree;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

use tokio_util::sync::CancellationToken;

use crate::host::{Config, Host, Level};
use crate::store::Database;
use crate::store::sql::{Lane, LaneMessages};
use crate::tasks::lock;
use kchess_contracts::CoreEvent;
use kchess_contracts::check::PgnPacking;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{DatabaseInfo, DatabaseSource, GameDbPhase as Phase, GameDbProgress};
use kchess_domain::gamedb;

/// Tree rows an import holds in memory before it writes a run file: 7/8 of a 2^21-slot table,
/// the most it holds without growing, at 64 bytes a slot some 130 MB.
const TREE_ROWS: usize = 1_835_008;
/// Tree rows held for a few games saved from the board: its full table would take 130 MB for
/// one game's forty rows.
const FEW_ROWS: usize = 4_096;
/// The files a copy writes its games to before it imports them, swept as the run files are.
const COPY_PREFIX: &str = ".copy-";
/// How often an import reports its progress.
const REPORT_EVERY: Duration = Duration::from_millis(250);

/// Sets its flag when dropped: a lookup's caller holds it, so the replay it stops ends with it.
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// The running import: cancelled through the token.
struct Running {
    cancel: CancellationToken,
    database: String,
}

struct Inner {
    host: Arc<dyn Host>,
    profile: PathBuf,
    dir: PathBuf,
    readers: Mutex<HashMap<String, Arc<Lane>>>,
    running: Mutex<Option<Arc<Running>>>,
    /// The games the last position search found, for its other pages.
    listed: Arc<explore::Listed>,
    /// "Your games" and the keeper that rebuilds it.
    own: own::Own,
    deleted: Mutex<HashMap<String, tempfile::TempPath>>,
    /// Tests: imports stay open until they are cancelled (`hold_imports`).
    #[cfg(test)]
    hold_imports: AtomicBool,
}

pub struct GameDbService {
    inner: Arc<Inner>,
}

/// The running import, released when dropped: cancelled, and its end reported to every window
/// (cancelled, when it ended without saying how, as when its caller went away).
struct Importing<'a> {
    inner: &'a Inner,
    running: Arc<Running>,
    end: Option<GameDbProgress>,
}

impl Drop for Importing<'_> {
    fn drop(&mut self) {
        self.running.cancel.cancel();
        {
            let mut running = lock(&self.inner.running);
            if running
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, &self.running))
            {
                running.take();
            }
        }
        let end = self.end.take().unwrap_or_else(|| GameDbProgress {
            phase: Phase::Cancelled,
            database: self.running.database.clone(),
            games: 0,
            skipped: 0,
            bytes: 0,
            total_bytes: None,
            message: None,
        });
        self.inner.host.emit(CoreEvent::GameDbProgress(end));
        // A rebuild of "Your games" waiting for the import to end goes ahead.
        self.inner.own.idle.notify_waiters();
    }
}

/// Reports an import's progress to every window, at most every `REPORT_EVERY`.
struct Reporter {
    host: Arc<dyn Host>,
    database: String,
    cancel: CancellationToken,
    last: Option<Instant>,
    /// What the same run added before this file: the broadcast games' earlier months.
    earlier: import::Count,
    /// The month of the broadcast games being brought in, as the progress names it.
    month: Option<String>,
    /// Tests: the run stays at its first report of games read until it is cancelled.
    #[cfg(test)]
    hold: bool,
}

impl Reporter {
    fn new(host: &Arc<dyn Host>, database: &str, cancel: &CancellationToken) -> Reporter {
        Reporter {
            host: Arc::clone(host),
            database: database.to_string(),
            cancel: cancel.clone(),
            last: None,
            earlier: import::Count::default(),
            month: None,
            #[cfg(test)]
            hold: false,
        }
    }

    fn send(&mut self, phase: Phase, count: import::Count, force: bool) {
        if !force && self.last.is_some_and(|last| last.elapsed() < REPORT_EVERY) {
            return;
        }
        self.last = Some(Instant::now());
        let count = import::Count {
            games: self.earlier.games + count.games,
            skipped: self.earlier.skipped + count.skipped,
            ..count
        };
        self.host.emit(CoreEvent::GameDbProgress(progress(
            phase,
            &self.database,
            count,
            self.month.clone(),
        )));
    }
}

impl import::Watch for Reporter {
    fn reading(&mut self, count: import::Count) {
        self.send(Phase::Reading, count, false);
        // On the import's own blocking thread, so waiting holds only the import.
        #[cfg(test)]
        if self.hold {
            tokio::runtime::Handle::current().block_on(self.cancel.cancelled());
        }
    }

    fn indexing(&mut self, count: import::Count) {
        self.send(Phase::Indexing, count, true);
    }

    fn cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
}

fn progress(
    phase: Phase,
    database: &str,
    count: import::Count,
    message: Option<String>,
) -> GameDbProgress {
    GameDbProgress {
        phase,
        database: database.to_string(),
        games: count.games,
        skipped: count.skipped,
        bytes: count.bytes,
        total_bytes: (count.total_bytes > 0).then_some(count.total_bytes),
        message,
    }
}

/// A new database's id: its name's letters, then a random suffix so names may repeat.
fn new_id(name: &str) -> String {
    let mut stem: String = gamedb::fold_name(name)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .filter(|c| c.is_ascii())
        .take(28)
        .collect();
    stem = stem.trim_matches('-').to_string();
    if stem.is_empty() {
        stem = "games".to_string();
    }
    let mut suffix = [0u8; 3];
    if getrandom::fill(&mut suffix).is_err() {
        // No random bytes: the clock still tells two imports a second apart.
        suffix.copy_from_slice(&crate::time::now_ms().to_le_bytes()[..3]);
    }
    format!("{stem}-{:02x}{:02x}{:02x}", suffix[0], suffix[1], suffix[2])
}

/// The name a file gives a database: its name without `.pgn`, `.pgn.zst`, `.zip` or `.7z`.
fn file_stem(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let lower = name.to_ascii_lowercase();
    let stem = [
        ".pgn.zst", ".pgn.bz2", ".pgn.zip", ".pgn.7z", ".zip", ".7z", ".pgn",
    ]
    .iter()
    .find_map(|ext| {
        lower
            .ends_with(ext)
            .then(|| &name[..name.len() - ext.len()])
    })
    .unwrap_or(&name);
    let stem: String = stem.trim().chars().take(80).collect();
    if stem.is_empty() {
        "Games".to_string()
    } else {
        stem
    }
}

impl Inner {
    fn file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.{}", schema::EXTENSION))
    }

    /// The read lane of database `id`, made on first use.
    fn reader(&self, id: &str) -> Result<Arc<Lane>> {
        if !kchess_contracts::check::is_database_id(id) || !self.file(id).is_file() {
            return Err(CoreError::new("That database is not on this computer."));
        }
        let mut readers = lock(&self.readers);
        if let Some(lane) = readers.get(id) {
            return Ok(Arc::clone(lane));
        }
        let path = self.file(id);
        let lane = Arc::new(Lane::new(
            "gamedb",
            LaneMessages {
                closed: "Game database closed.",
                stopped: "Game database stopped. Retry the operation.",
            },
            Arc::clone(&self.host),
            move |host| {
                // A file an older release wrote gains what lookups and searches read (the
                // replay index, its names' words); one that cannot is still read, more slowly.
                if let Err(error) = schema::upgrade(&path) {
                    host.log(
                        Level::Warn,
                        "gamedb",
                        &format!("Could not upgrade a game database: {}", error.message),
                    );
                }
                schema::open_read(&path)
            },
        ));
        readers.insert(id.to_string(), Arc::clone(&lane));
        Ok(lane)
    }

    /// Stops reading database `id`: its file is released before it is replaced or removed.
    async fn release(&self, id: &str) {
        let lane = lock(&self.readers).remove(id);
        if let Some(lane) = lane {
            lane.close().await;
        }
    }

    fn running(&self) -> Option<Arc<Running>> {
        lock(&self.running).clone()
    }

    fn logged<T>(&self, method: &str, result: Result<T>) -> Result<T> {
        crate::host::logged(&*self.host, "gamedb", "Game database", method, result)
    }

    /// What an earlier run left when it was stopped mid-import: partial files and run files.
    /// Only while nothing writes a database: the slot's lock is held, so none starts meanwhile.
    fn sweep(&self) {
        let running = lock(&self.running);
        if running.is_some() || self.own.building() {
            return;
        }
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            // The run files of the opening tree and of the position index.
            if name.starts_with(".tree-") || name.starts_with(".deep-") {
                std::fs::remove_dir_all(&path).ok();
            } else if name.starts_with(COPY_PREFIX) {
                std::fs::remove_file(&path).ok();
            } else if name.ends_with(".partial") {
                import::remove_files(&path);
            }
        }
    }

    fn ids(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut ids: Vec<String> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                (path.extension()? == schema::EXTENSION)
                    .then(|| path.file_stem()?.to_str().map(str::to_string))?
            })
            .filter(|id| kchess_contracts::check::is_database_id(id))
            .collect();
        ids.sort();
        ids
    }

    async fn info(&self, id: &str) -> Result<Option<DatabaseInfo>> {
        let bytes = std::fs::metadata(self.file(id)).map_or(0, |m| m.len())
            + std::fs::metadata(self.dir.join(format!("{id}.{}-wal", schema::EXTENSION)))
                .map_or(0, |m| m.len());
        let lane = self.reader(id)?;
        let id = id.to_string();
        lane.run(move |db| schema::info(db, &id, bytes)).await
    }

    /// Where an import writes the new database `id`: a `.partial` file renamed into place.
    fn new_target(
        &self,
        id: &str,
        name: String,
        source: DatabaseSource,
        attribution: Option<String>,
    ) -> import::Target {
        import::Target::New {
            partial: self.dir.join(format!("{id}.{}.partial", schema::EXTENSION)),
            file: self.file(id),
            name,
            source,
            attribution,
        }
    }

    /// Runs one import on a blocking thread: the file `open` gives into `target`. A new
    /// database's file is made private once it is in place.
    async fn run_import(
        &self,
        target: import::Target,
        packing: PgnPacking,
        mut reporter: Reporter,
        open: impl FnOnce() -> Result<import::Source> + Send + 'static,
    ) -> Result<import::Count> {
        let dir = self.dir.clone();
        tokio::task::spawn_blocking(move || {
            let result = open().and_then(|source| {
                import::run(source, packing, &target, &dir, TREE_ROWS, &mut reporter)
            });
            if let import::Target::New { file, .. } = &target
                && result.is_ok()
            {
                crate::store::restrict_database(file, reporter.host.as_ref(), "gamedb");
            }
            result
        })
        .await
        .map_err(|_| CoreError::new("The import stopped. Try again."))?
    }
}

/// The databases `files` names, open to read; one being written for the first time is left out,
/// having nothing to read yet.
fn open_references(
    files: Vec<(String, PathBuf)>,
    stopped: &Arc<AtomicBool>,
) -> Vec<(String, rusqlite::Connection)> {
    files
        .into_iter()
        .filter_map(|(id, file)| Some((id, open_stoppable(&file, stopped).ok()?)))
        .collect()
}

/// `file` opened for one read its caller may give up on: once `stopped` is raised, the
/// statement running is interrupted, not only the loop between them.
fn open_stoppable(file: &Path, stopped: &Arc<AtomicBool>) -> Result<rusqlite::Connection> {
    let mut db = schema::open_read(file)?;
    crate::store::sql::stop_when(&mut db, Arc::clone(stopped))?;
    Ok(db)
}

/// What a download asked to stop answers, whatever stopped it.
fn cancelled() -> CoreError {
    CoreError::new("Download cancelled.")
}

/// The last report of a run that ended in `error`: cancelled when it was asked to stop.
fn failed(running: &Running, database: &str, error: &CoreError) -> GameDbProgress {
    let phase = if running.cancel.is_cancelled() {
        Phase::Cancelled
    } else {
        Phase::Failed
    };
    progress(
        phase,
        database,
        import::Count::default(),
        (phase == Phase::Failed).then(|| error.message.clone()),
    )
}

impl GameDbService {
    pub fn new(config: &Config, host: Arc<dyn Host>) -> GameDbService {
        GameDbService {
            inner: Arc::new(Inner {
                host,
                profile: config.data_dir.clone(),
                dir: config.data_dir.join("databases"),
                readers: Mutex::new(HashMap::new()),
                running: Mutex::new(None),
                listed: Arc::default(),
                own: own::Own::new(),
                deleted: Mutex::new(HashMap::new()),
                #[cfg(test)]
                hold_imports: AtomicBool::new(false),
            }),
        }
    }

    /// Keeps "Your games" in step with `database`'s own games, from now until `stop`.
    pub fn keep_own(&self, database: Arc<Database>) {
        own::start(&self.inner, database, own::QUIET);
    }

    /// `keep_own`, following the games once they have not changed for `quiet`.
    #[cfg(test)]
    fn keep_own_after(&self, database: Arc<Database>, quiet: Duration) {
        own::start(&self.inner, database, quiet);
    }

    /// Every import from now on stays open, at its first report of games read, until it is
    /// cancelled: a test acts while one runs however fast the import would be.
    #[cfg(test)]
    fn hold_imports(&self) {
        self.inner.hold_imports.store(true, Ordering::SeqCst);
    }

    /// What the keeper of "Your games" has done, as it does it.
    #[cfg(test)]
    fn own_report(&self) -> tokio::sync::watch::Receiver<own::Report> {
        own::report(&self.inner)
    }

    /// Tests: "Your games" follows the games as they are now, without waiting for quiet; what the
    /// keeper has done once it has.
    #[cfg(any(test, feature = "test-support"))]
    pub async fn settle_own(&self) -> own::Report {
        own::settle(&self.inner).await
    }

    /// Tests: the hold on the keeper's passes (`own::Held`).
    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn own_hold(&self) -> &tokio::sync::watch::Sender<own::Held> {
        &self.inner.own.held
    }

    /// Stops the import and the rebuild of "Your games"; `close` waits for them to end.
    pub fn stop(&self) {
        self.cancel();
        own::stop(&self.inner);
    }

    /// Stops the import and the rebuild of "Your games", waits for the rebuild to end, and
    /// releases every file.
    pub async fn close(&self) {
        self.stop();
        own::close(&self.inner).await;
        let lanes: Vec<Arc<Lane>> = lock(&self.inner.readers).drain().map(|(_, l)| l).collect();
        for lane in lanes {
            lane.close().await;
        }
    }
}

/// A database made from `pgn` in the profile `data_dir`, as an import leaves it: for test
/// profiles and fixtures. Answers the new database's id.
#[cfg(test)]
pub(crate) fn write_database(data_dir: &Path, name: &str, pgn: &str) -> Result<String> {
    struct Quiet;
    impl import::Watch for Quiet {
        fn reading(&mut self, _: import::Count) {}
        fn indexing(&mut self, _: import::Count) {}
        fn cancelled(&self) -> bool {
            false
        }
    }
    let source =
        tempfile::tempdir().map_err(|e| CoreError::caused_by("No temporary folder.", e))?;
    let path = source.path().join("games.pgn");
    std::fs::write(&path, pgn)
        .map_err(|e| CoreError::caused_by("Could not write the games.", e))?;
    let dir = data_dir.join("databases");
    std::fs::create_dir_all(&dir).map_err(|e| CoreError::caused_by("No databases folder.", e))?;
    let id = new_id(name);
    let file = dir.join(format!("{id}.{}", schema::EXTENSION));
    let target = import::Target::New {
        partial: dir.join(format!("{id}.{}.partial", schema::EXTENSION)),
        file,
        name: name.to_string(),
        source: DatabaseSource::Imported,
        attribution: None,
    };
    let source = import::Source::chosen(&path, data_dir)?;
    import::run(
        source,
        PgnPacking::Plain,
        &target,
        &dir,
        TREE_ROWS,
        &mut Quiet,
    )?;
    Ok(id)
}

#[cfg(test)]
mod tests;
