use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{ChesscomAccount, ChesscomPlayer, ChesscomRating, ChesscomSpeed};
use kchess_core_base::host::{Host, Level};
use kchess_core_base::net::{Builder, Http, read_bounded, retry_after};
use kchess_core_base::tasks::{SingleFlight, lock};
use kchess_core_store::store::chesscom as store;
use kchess_core_store::store::games::MAX_GAMES;
use kchess_core_store::store::{Database, StoreContext};
use kchess_readers::chesscom::{archive_month, game_row};

const BASE_URL: &str = kchess_core_base::sources::CHESSCOM.url;

const MAX_RETRY_WAIT: Duration = Duration::from_secs(60);
const RETRIES: usize = 2;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_BODY: usize = 64 * 1024 * 1024;

pub struct Chesscom {
    http: Http,
    base: String,
    database: Arc<Database>,
    host: Arc<dyn Host>,
    lifetime: CancellationToken,
    turn: tokio::sync::Mutex<()>,
    syncs: SingleFlight<Result<usize>>,
    epochs: Mutex<HashMap<String, u64>>,
    removals: watch::Sender<()>,
}

type Current<'a> = &'a (dyn Fn() -> bool + Sync);

struct Answer {
    status: StatusCode,
    etag: Option<String>,
    last_modified: Option<String>,
    retry_after: Option<Duration>,
    body: Vec<u8>,
}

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

fn spelled(profile: &Value, name: &str) -> String {
    profile
        .get("url")
        .and_then(Value::as_str)
        .and_then(|url| url.trim_end_matches('/').rsplit('/').next())
        .filter(|spelled| spelled.eq_ignore_ascii_case(name))
        .map_or_else(|| name.to_string(), str::to_string)
}

fn player_of(name: &str, profile: &Value, stats: &Value) -> ChesscomPlayer {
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

fn this_month() -> String {
    let days = kchess_core_base::time::now_ms().div_euclid(86_400_000);
    let (year, month, _) = kchess_domain::calendar::civil_from_days(days).unwrap_or((1970, 1, 1));
    format!("{year:04}/{month:02}")
}

impl Chesscom {
    pub fn new(
        database: Arc<Database>,
        host: Arc<dyn Host>,
        origin: Option<String>,
        lifetime: CancellationToken,
    ) -> Result<Chesscom> {
        let http = Http::build(
            kchess_host::http::client()
                .user_agent(format!("{} (game sync)", kchess_contracts::USER_AGENT))
                .connect_timeout(Duration::from_secs(15)),
            Some(REQUEST_TIMEOUT),
            None,
            host.transport(),
        )
        .map_err(|cause| CoreError::caused_by("Could not start a connection.", cause))?;
        Ok(Chesscom {
            http,
            base: origin.unwrap_or_else(|| BASE_URL.to_string()),
            database,
            host,
            lifetime,
            turn: tokio::sync::Mutex::new(()),
            syncs: SingleFlight::default(),
            epochs: Mutex::new(HashMap::new()),
            removals: watch::Sender::new(()),
        })
    }

    pub fn abort(&self) {
        self.lifetime.cancel();
    }

    fn epoch(&self, name: &str) -> u64 {
        lock(&self.epochs)
            .get(&name.to_lowercase())
            .copied()
            .unwrap_or(0)
    }

    fn current(&self, name: &str, epoch: u64) -> bool {
        self.epoch(name) == epoch && !self.lifetime.is_cancelled()
    }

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
                .retry_after
                .unwrap_or(Duration::from_secs(5))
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

    async fn read(request: Builder) -> Result<Answer> {
        let mut response = request.send().await.map_err(|_| unreachable())?;
        let status = response.status();
        let header = |name| {
            response
                .headers()
                .get(name)
                .and_then(|value: &reqwest::header::HeaderValue| value.to_str().ok())
                .map(str::to_string)
        };
        let (etag, last_modified, retry_after) = if status == StatusCode::TOO_MANY_REQUESTS {
            (None, None, retry_after(response.headers()))
        } else {
            (header(ETAG), header(LAST_MODIFIED), None)
        };
        let body = read_bounded(&mut response, MAX_BODY)
            .await
            .map_err(|_| unreachable())?
            .ok_or_else(|| CoreError::new("Chess.com sent more than KChess reads."))?;
        Ok(Answer {
            status,
            etag,
            last_modified,
            retry_after,
            body,
        })
    }

    fn json(answer: &Answer) -> Result<Value> {
        serde_json::from_slice(&answer.body)
            .map_err(|_| CoreError::new("Chess.com sent an answer KChess cannot read."))
    }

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

    pub async fn add(&self, name: &str) -> Result<Vec<ChesscomAccount>> {
        let epoch = self.epoch(name);
        let current = || self.current(name, epoch);
        let spelled = self.player(name, &current).await?;
        let added = spelled.clone();
        self.database
            .write_admitted(|| {
                if !current() {
                    return Err(cancelled());
                }
                Ok(move |ctx: &StoreContext| store::add_account(ctx.db, &added))
            })
            .await?;
        self.sync_logged(&spelled, epoch).await?;
        self.accounts().await
    }

    async fn accounts(&self) -> Result<Vec<ChesscomAccount>> {
        self.database
            .read_async(|ctx| store::accounts(ctx.db))
            .await
    }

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

    pub async fn sync(&self, name: Option<&str>) -> Result<Vec<ChesscomAccount>> {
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
        let started_at = kchess_core_base::time::now_ms();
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
            let mut months = self.listed_months(name, &current).await?;
            months.retain(|month| from.is_none_or(|from| month.as_str() >= from));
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
