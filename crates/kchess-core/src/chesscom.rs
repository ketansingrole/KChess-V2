//! Chess.com game sync over its public API (`api.chess.com/pub`), which needs no login: a
//! player's monthly archives are read and their games kept as synced games
//! (`store.chesscom.*`, `kchess_domain::chesscom::game_row`).
//!
//! Chess.com asks API clients to send requests one at a time, so every request waits its turn
//! here. A rate-limited request (429) waits as long as the answer asks (capped) and is tried again;
//! only reads are sent, so a retry can never repeat a change. A month that has ended and was read
//! in full is not asked for again, and an unchanged month is answered `304 Not Modified`, so a
//! sync reads one small list and usually one month.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, RETRY_AFTER};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::host::{Host, Level};
use crate::store::Database;
use crate::store::StoreContext;
use crate::store::chesscom as store;
use crate::store::games::MAX_GAMES;
use crate::tasks::lock;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{ChesscomAccount, ChesscomPlayer, ChesscomRating, ChesscomSpeed};
use kchess_domain::chesscom::{archive_month, game_row};

/// Chess.com's public API.
pub const BASE_URL: &str = crate::sources::CHESSCOM.url;

/// The longest a rate-limited request waits before it is tried again.
const MAX_RETRY_WAIT: Duration = Duration::from_secs(60);
/// How often a rate-limited request is tried again before the sync gives up.
const RETRIES: usize = 2;
/// A whole request, headers and body.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
/// The largest answer read: a month of a very busy player is a few megabytes.
const MAX_BODY: usize = 64 * 1024 * 1024;

/// The Chess.com sync of one core.
pub struct Chesscom {
    http: crate::net::Http,
    base: String,
    database: Arc<Database>,
    host: Arc<dyn Host>,
    lifetime: CancellationToken,
    /// One request at a time, as Chess.com asks.
    turn: tokio::sync::Mutex<()>,
    /// The sync running per player (lowercase name), which a second request joins.
    syncs: crate::tasks::SingleFlight<Result<usize>>,
    /// Bumped when a player is removed, so an add or sync that started before stops and writes
    /// nothing after.
    epochs: Mutex<HashMap<String, u64>>,
    /// Signals each removal, so a request in flight for a removed player stops waiting at once.
    removals: watch::Sender<()>,
}

/// Whether the add or sync that asks still owns its player: no removal and no close since.
type Current<'a> = &'a (dyn Fn() -> bool + Sync);

/// An answer: its status, validators and body.
struct Answer {
    status: StatusCode,
    etag: Option<String>,
    last_modified: Option<String>,
    body: Vec<u8>,
}

/// One month of a player's archive as the store keeps it: its validators for the next request,
/// whether the month is over, and the games read from it.
struct MonthArchive<'a> {
    month: &'a str,
    etag: Option<&'a str>,
    last_modified: Option<&'a str>,
    complete: bool,
    games: &'a [Value],
}

fn cancelled() -> CoreError {
    CoreError::new("Sync was cancelled.")
}

fn unreachable() -> CoreError {
    CoreError::new("Chess.com could not be reached. Try again later.")
}

fn no_such_player(name: &str) -> CoreError {
    CoreError::new(format!("No Chess.com player is called {name}."))
}

/// `name` as Chess.com spells it: the profile's `url` ends with the name in its own case, while
/// its `username` is lowercase.
fn spelled(profile: &Value, name: &str) -> String {
    profile
        .get("url")
        .and_then(Value::as_str)
        .and_then(|url| url.trim_end_matches('/').rsplit('/').next())
        .filter(|spelled| spelled.eq_ignore_ascii_case(name))
        .map_or_else(|| name.to_string(), str::to_string)
}

/// The player a profile and its stats describe; a speed without a current rating is left out.
/// Chess.com's times are in seconds.
pub fn player_of(name: &str, profile: &Value, stats: &Value) -> ChesscomPlayer {
    let text = |key: &str| {
        profile
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    let millis = |value: Option<&Value>| value.and_then(Value::as_i64).map(|at| at * 1000);
    let ratings = [
        (ChesscomSpeed::Bullet, "chess_bullet"),
        (ChesscomSpeed::Blitz, "chess_blitz"),
        (ChesscomSpeed::Rapid, "chess_rapid"),
        (ChesscomSpeed::Daily, "chess_daily"),
        (ChesscomSpeed::Daily960, "chess960_daily"),
    ]
    .into_iter()
    .filter_map(|(speed, key)| {
        let stat = stats.get(key)?;
        let last = stat.get("last")?;
        let best = stat.get("best");
        let record = stat.get("record");
        let count = |key: &str| {
            record
                .and_then(|record| record.get(key))
                .and_then(Value::as_i64)
                .unwrap_or_default()
        };
        Some(ChesscomRating {
            speed,
            rating: last.get("rating")?.as_i64()?,
            deviation: last.get("rd").and_then(Value::as_i64),
            rated_at: millis(last.get("date")),
            best: best
                .and_then(|best| best.get("rating"))
                .and_then(Value::as_i64),
            best_at: millis(best.and_then(|best| best.get("date"))),
            win: count("win"),
            draw: count("draw"),
            loss: count("loss"),
        })
    })
    .collect();
    ChesscomPlayer {
        username: spelled(profile, name),
        title: text("title"),
        name: text("name"),
        joined_at: millis(profile.get("joined")),
        seen_at: millis(profile.get("last_online")),
        ratings,
    }
}

/// The current month (UTC) as an archive names it, `2024/03`.
fn this_month() -> String {
    let days = crate::time::now_ms().div_euclid(86_400_000);
    let (year, month, _) = kchess_domain::calendar::civil_from_days(days).unwrap_or((1970, 1, 1));
    format!("{year:04}/{month:02}")
}

impl Chesscom {
    /// The sync over the core's database; `origin` replaces Chess.com (only the tests set it).
    pub fn new(
        database: Arc<Database>,
        host: Arc<dyn Host>,
        origin: Option<String>,
        lifetime: CancellationToken,
    ) -> kchess_contracts::error::Result<Chesscom> {
        let http = crate::net::Http::build(
            kchess_host::http::client()
                .user_agent(format!("{} (game sync)", crate::USER_AGENT))
                .connect_timeout(Duration::from_secs(15)),
            Some(REQUEST_TIMEOUT),
            None,
            host.transport(),
        )
        .map_err(|cause| {
            kchess_contracts::error::CoreError::new(format!("Could not start HTTP: {cause}"))
        })?;
        Ok(Chesscom {
            http,
            base: origin.unwrap_or_else(|| BASE_URL.to_string()),
            database,
            host,
            lifetime,
            turn: tokio::sync::Mutex::new(()),
            syncs: crate::tasks::SingleFlight::default(),
            epochs: Mutex::new(HashMap::new()),
            removals: watch::Sender::new(()),
        })
    }

    /// Cancels the requests in flight; called when the core closes.
    pub fn abort(&self) {
        self.lifetime.cancel();
    }

    fn epoch(&self, name: &str) -> u64 {
        lock(&self.epochs)
            .get(&name.to_lowercase())
            .copied()
            .unwrap_or(0)
    }

    /// Whether `name` has not been removed since `epoch` and the core is open.
    fn current(&self, name: &str, epoch: u64) -> bool {
        self.epoch(name) == epoch && !self.lifetime.is_cancelled()
    }

    /// Ends once `current` no longer holds: the player was removed or the core closed.
    async fn overtaken(&self, current: Current<'_>) {
        let mut removals = self.removals.subscribe();
        tokio::select! {
            () = self.lifetime.cancelled() => {}
            () = async {
                while current() {
                    if removals.changed().await.is_err() {
                        std::future::pending::<()>().await;
                    }
                }
            } => {}
        }
    }

    /// A GET, in its turn, tried again after a rate limit; it stops as soon as `current` does
    /// not hold, so a removal or a close reaches the request in flight.
    async fn get(
        &self,
        path: &str,
        validators: (Option<&str>, Option<&str>),
        current: Current<'_>,
    ) -> Result<Answer> {
        let url = format!("{}{path}", self.base);
        for attempt in 0..=RETRIES {
            let answer = {
                let _turn = self.turn.lock().await;
                if !current() {
                    return Err(cancelled());
                }
                let mut request = self.http.get(&url).header("Accept", "application/json");
                if let Some(etag) = validators.0 {
                    request = request.header(IF_NONE_MATCH, etag);
                }
                if let Some(modified) = validators.1 {
                    request = request.header(IF_MODIFIED_SINCE, modified);
                }
                tokio::select! {
                    () = self.overtaken(current) => return Err(cancelled()),
                    answer = Self::read(request) => answer?,
                }
            };
            if answer.status != StatusCode::TOO_MANY_REQUESTS || attempt == RETRIES {
                return Ok(answer);
            }
            let wait = answer
                .etag
                .as_deref()
                .and_then(|seconds| seconds.parse::<u64>().ok())
                .map_or(Duration::from_secs(5), Duration::from_secs)
                .min(MAX_RETRY_WAIT);
            self.host.log(
                Level::Info,
                "chesscom",
                &format!("Rate limited; trying again in {}s", wait.as_secs()),
            );
            tokio::select! {
                () = self.overtaken(current) => return Err(cancelled()),
                () = tokio::time::sleep(wait) => {}
            }
        }
        Err(unreachable())
    }

    /// Sends a request and reads its answer, bounded. A 429's `Retry-After` is carried in `etag`.
    async fn read(request: crate::net::Builder) -> Result<Answer> {
        let mut response = request.send().await.map_err(|_| unreachable())?;
        let status = response.status();
        let header = |name| {
            response
                .headers()
                .get(name)
                .and_then(|value: &reqwest::header::HeaderValue| value.to_str().ok())
                .map(str::to_string)
        };
        let (etag, last_modified) = if status == StatusCode::TOO_MANY_REQUESTS {
            (header(RETRY_AFTER), None)
        } else {
            (header(ETAG), header(LAST_MODIFIED))
        };
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| unreachable())? {
            if body.len() + chunk.len() > MAX_BODY {
                return Err(CoreError::new("Chess.com sent more than KChess reads."));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Answer {
            status,
            etag,
            last_modified,
            body,
        })
    }

    fn json(answer: &Answer) -> Result<Value> {
        serde_json::from_slice(&answer.body)
            .map_err(|_| CoreError::new("Chess.com sent an answer KChess cannot read."))
    }

    /// Whether Chess.com knows the player: their name as Chess.com spells it.
    async fn player(&self, name: &str, current: Current<'_>) -> Result<String> {
        let answer = self
            .get(
                &format!("/pub/player/{}", name.to_lowercase()),
                (None, None),
                current,
            )
            .await?;
        match answer.status {
            StatusCode::OK => Ok(spelled(&Self::json(&answer)?, name)),
            StatusCode::NOT_FOUND | StatusCode::GONE => Err(no_such_player(name)),
            _ => Err(unreachable()),
        }
    }

    /// A player's public profile and their stats, read in turn with the sync's requests. Nothing
    /// is stored.
    pub async fn profile(&self, name: &str) -> Result<ChesscomPlayer> {
        let current = || !self.lifetime.is_cancelled();
        let player = name.to_lowercase();
        let read = |answer: Answer| match answer.status {
            StatusCode::OK => Self::json(&answer),
            StatusCode::NOT_FOUND | StatusCode::GONE => Err(no_such_player(name)),
            _ => Err(unreachable()),
        };
        let path = format!("/pub/player/{player}");
        let profile = read(self.get(&path, (None, None), &current).await?)?;
        let stats = read(
            self.get(&format!("{path}/stats"), (None, None), &current)
                .await?,
        )?;
        Ok(player_of(name, &profile, &stats))
    }

    /// Adds a player Chess.com knows, then syncs their games. A removal
    /// of the player before it ends wins: the player is not added back, and the add fails.
    pub async fn add(&self, name: &str) -> Result<Vec<ChesscomAccount>> {
        let epoch = self.epoch(name);
        let current = || self.current(name, epoch);
        let spelled = self.player(name, &current).await?;
        // `current` is read once the database admits the call, so a removal is either before
        // it (no add) or after it (the removal deletes the player).
        let added = spelled.clone();
        self.database
            .write_admitted(|| {
                if !current() {
                    return Err(cancelled());
                }
                Ok(move |ctx: &StoreContext| store::add_account(ctx.db, &added))
            })
            .await?;
        // The player stays added when their games cannot be read yet: Sync tries again. The
        // player synced is the one just added, never a re-read list a removal has changed since.
        self.sync_logged(&spelled, epoch).await?;
        self.accounts().await
    }

    async fn accounts(&self) -> Result<Vec<ChesscomAccount>> {
        self.database
            .read_async(|ctx| store::accounts(ctx.db))
            .await
    }

    /// Stops an add or sync in flight, then deletes the player.
    pub async fn remove(&self, name: &str) -> Result<Vec<ChesscomAccount>> {
        let key = name.to_lowercase();
        *lock(&self.epochs).entry(key.clone()).or_insert(0) += 1;
        self.removals.send_replace(());
        self.syncs.forget(&key);
        let name = name.to_string();
        self.database
            .write_async(move |ctx| store::remove_account(ctx.db, &name))
            .await
    }

    /// One player's games, or every player's in turn. Every player still
    /// syncs when one fails; the first failure is reported afterwards.
    pub async fn sync(&self, name: Option<&str>) -> Result<Vec<ChesscomAccount>> {
        // Taken before the players are read: a removal after this stops that player's sync.
        let epochs = lock(&self.epochs).clone();
        let names: Vec<String> = self
            .accounts()
            .await?
            .into_iter()
            .map(|account| account.username)
            .filter(|stored| name.is_none_or(|wanted| stored.eq_ignore_ascii_case(wanted)))
            .collect();
        let mut first_error = None;
        for name in &names {
            let epoch = epochs.get(&name.to_lowercase()).copied().unwrap_or(0);
            if let Err(cause) = self.sync_logged(name, epoch).await {
                first_error.get_or_insert(cause);
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => self.accounts().await,
        }
    }

    /// One player's sync as of `epoch`, its failure logged.
    async fn sync_logged(&self, name: &str, epoch: u64) -> Result<usize> {
        let result = self.sync_one(name, epoch).await;
        if let Err(cause) = &result {
            self.host.log(
                Level::Warn,
                "chesscom",
                &format!("Game sync failed: {name} {}", cause.message),
            );
        }
        result
    }

    /// One player's sync as of `epoch`; a second request for the same player joins the running
    /// one.
    async fn sync_one(&self, name: &str, epoch: u64) -> Result<usize> {
        let run = async {
            let result = self.run(name, epoch).await;
            if let Ok(fetched) = &result {
                self.host.log(
                    Level::Info,
                    "chesscom",
                    &format!("Game sync completed: {name} fetched={fetched}"),
                );
            }
            result
        };
        self.syncs
            .run(&name.to_lowercase(), run, || Err(cancelled()))
            .await
    }

    async fn run(&self, name: &str, epoch: u64) -> Result<usize> {
        let current = || self.current(name, epoch);
        let started_at = crate::time::now_ms();
        let months = self.listed_months(name, &current).await?;
        let owner = name.to_string();
        let stored = self
            .database
            .read_async(move |ctx| store::archives(ctx.db, &owner))
            .await?;
        let known: HashMap<String, &Value> = stored
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|row| Some((row.get("month")?.as_str()?.to_string(), row)))
            .collect();
        let now = this_month();
        let mut fetched = 0usize;
        // Newest first: the games kept are the newest, so once there are enough the older
        // months are marked read without being downloaded.
        for month in months.iter().rev() {
            let previous = known.get(month);
            let complete_before = previous
                .and_then(|row| row.get("complete"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if complete_before {
                continue;
            }
            let ended = month.as_str() < now.as_str();
            if fetched >= MAX_GAMES as usize {
                let archive = MonthArchive {
                    month,
                    etag: None,
                    last_modified: None,
                    complete: ended,
                    games: &[],
                };
                self.save(name, archive, &current).await?;
                continue;
            }
            fetched += self
                .read_month(name, month, previous.copied(), ended, &current)
                .await?;
        }
        if !current() {
            return Err(cancelled());
        }
        let owner = name.to_string();
        self.database
            .write_admitted(|| {
                if !current() {
                    return Err(cancelled());
                }
                Ok(move |ctx: &StoreContext| store::finish_sync(ctx.db, &owner, started_at))
            })
            .await?;
        Ok(fetched)
    }

    /// The months of `name`'s archives Chess.com lists, oldest first, each once.
    async fn listed_months(&self, name: &str, current: Current<'_>) -> Result<Vec<String>> {
        let player = name.to_lowercase();
        let list = self
            .get(
                &format!("/pub/player/{player}/games/archives"),
                (None, None),
                current,
            )
            .await?;
        match list.status {
            StatusCode::OK => {}
            StatusCode::NOT_FOUND | StatusCode::GONE => return Err(no_such_player(name)),
            _ => return Err(unreachable()),
        }
        // An answer without its list is not an empty one: it once marked the account synced
        // with nothing read.
        let index = Self::json(&list)?;
        let listed = index
            .get("archives")
            .and_then(Value::as_array)
            .ok_or_else(|| CoreError::new("Chess.com sent an answer KChess cannot read."))?;
        let mut months: Vec<String> = listed
            .iter()
            .filter_map(Value::as_str)
            .filter_map(archive_month)
            .collect();
        months.sort();
        months.dedup();
        Ok(months)
    }

    /// Reads one month of `name`'s archive, unless it is unchanged since `previous` (its stored
    /// row) read it, and saves it, `ended` or not. Answers how many games it brought.
    async fn read_month(
        &self,
        name: &str,
        month: &str,
        previous: Option<&Value>,
        ended: bool,
        current: Current<'_>,
    ) -> Result<usize> {
        let validator = |key| {
            previous
                .and_then(|row| row.get(key))
                .and_then(Value::as_str)
        };
        let player = name.to_lowercase();
        let answer = self
            .get(
                &format!("/pub/player/{player}/games/{month}"),
                (validator("etag"), validator("lastModified")),
                current,
            )
            .await?;
        match answer.status {
            StatusCode::NOT_MODIFIED => {
                if ended {
                    let archive = MonthArchive {
                        month,
                        etag: validator("etag"),
                        last_modified: validator("lastModified"),
                        complete: true,
                        games: &[],
                    };
                    self.save(name, archive, current).await?;
                }
            }
            StatusCode::OK => {
                // A month without its list of games is not read as an empty one: a past
                // month saved so was marked imported and never asked for again.
                let body = Self::json(&answer)?;
                let listed = body.get("games").and_then(Value::as_array).ok_or_else(|| {
                    CoreError::new("Chess.com sent an answer KChess cannot read.")
                })?;
                let games: Vec<Value> = listed
                    .iter()
                    .filter_map(|game| game_row(name, game))
                    .collect();
                let archive = MonthArchive {
                    month,
                    etag: answer.etag.as_deref(),
                    last_modified: answer.last_modified.as_deref(),
                    complete: ended,
                    games: &games,
                };
                self.save(name, archive, current).await?;
                return Ok(games.len());
            }
            StatusCode::NOT_FOUND | StatusCode::GONE => {}
            _ => return Err(unreachable()),
        }
        Ok(0)
    }

    /// Every game of `name`'s monthly archives, from the month `from` (`YYYY/MM`) on when given,
    /// oldest first, each given to `on_game` as Chess.com sent it; nothing is stored. The
    /// requests wait their turn with the sync's. `cancel` stops it at once.
    pub async fn player_games(
        &self,
        name: &str,
        from: Option<&str>,
        cancel: &CancellationToken,
        on_game: &mut (dyn FnMut(&Value) -> Result<()> + Send),
    ) -> Result<()> {
        let stopped = || CoreError::new("Download cancelled.");
        let current = || !cancel.is_cancelled() && !self.lifetime.is_cancelled();
        let player = name.to_lowercase();
        let read = async {
            let list = self
                .get(
                    &format!("/pub/player/{player}/games/archives"),
                    (None, None),
                    &current,
                )
                .await?;
            match list.status {
                StatusCode::OK => {}
                StatusCode::NOT_FOUND | StatusCode::GONE => return Err(no_such_player(name)),
                _ => return Err(unreachable()),
            }
            let index = Self::json(&list)?;
            let listed = index
                .get("archives")
                .and_then(Value::as_array)
                .ok_or_else(|| CoreError::new("Chess.com sent an answer KChess cannot read."))?;
            let mut months: Vec<String> = listed
                .iter()
                .filter_map(Value::as_str)
                .filter_map(archive_month)
                .filter(|month| from.is_none_or(|from| month.as_str() >= from))
                .collect();
            months.sort();
            months.dedup();
            for month in &months {
                let answer = self
                    .get(
                        &format!("/pub/player/{player}/games/{month}"),
                        (None, None),
                        &current,
                    )
                    .await?;
                match answer.status {
                    StatusCode::OK => {}
                    // A month listed but gone has no games to give.
                    StatusCode::NOT_FOUND | StatusCode::GONE => continue,
                    _ => return Err(unreachable()),
                }
                let body = Self::json(&answer)?;
                let games = body.get("games").and_then(Value::as_array).ok_or_else(|| {
                    CoreError::new("Chess.com sent an answer KChess cannot read.")
                })?;
                for game in games {
                    on_game(game)?;
                }
            }
            Ok(())
        };
        tokio::select! {
            () = cancel.cancelled() => Err(stopped()),
            result = read => match result {
                // A request turned away because the download stopped says so.
                Err(_) if cancel.is_cancelled() => Err(stopped()),
                other => other,
            },
        }
    }

    async fn save(
        &self,
        name: &str,
        archive: MonthArchive<'_>,
        current: Current<'_>,
    ) -> Result<()> {
        if !current() {
            return Err(cancelled());
        }
        let archive = json!({
            "username": name,
            "month": archive.month,
            "etag": archive.etag,
            "lastModified": archive.last_modified,
            "complete": archive.complete,
            "games": archive.games,
        });
        self.database
            .write_admitted(|| {
                if !current() {
                    return Err(cancelled());
                }
                Ok(move |ctx: &StoreContext| store::save_archive(ctx.db, &archive))
            })
            .await
    }
}
