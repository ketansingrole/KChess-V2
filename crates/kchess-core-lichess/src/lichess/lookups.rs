use kchess_domain::variant::Variant;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

use kchess_contracts::check::EXPLORER_RATINGS;
use kchess_contracts::types::{
    CloudEval, CloudLine, ExplorerGame, LookupMove, LookupOptions, PositionLookup,
    PositionLookupKind as Kind, SavedLookup as Cached, Speed, TablebaseCategory, UsageKind,
};

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use super::client::{Auth, Lane, LichessClient, Request};
use super::decode::{Loose, Text, read};
use super::policy::{Clock, Policy, timed_out};
use super::reviews::split_whitespace;
use crate::host::Host;
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_domain::color::{self, Color};
use kchess_domain::{js, position, replay};
use std::future::Future;

mod opening_info;

const CLOUD_TTL: Duration = Duration::from_secs(10 * 60);
const CLOUD_MAX: usize = 500;
const PENDING_MAX: usize = 16;
const DEFAULT_OPENING: &str = r#"{"speeds":["blitz","rapid","classical"]}"#;
const MAX_CACHED_GAMES: usize = 30;
const MAX_MOVES: usize = 256;
#[doc(hidden)]
pub const LOOKUP_TIMEOUT: Duration = Duration::from_secs(15);
const PLAYER_TIMEOUT: Duration = Duration::from_secs(60);
const CANCELLED: &str = "Position lookup was cancelled.";
const CONNECT_EXPLORER: &str =
    "Connect a Lichess account in Settings › Accounts to use the opening explorer.";

#[derive(Default)]
pub struct CloudCache {
    entries: Mutex<HashMap<String, CloudEntry>>,
}

struct CloudEntry {
    value: Option<CloudEval>,
    stored: Instant,
    used: Instant,
}

impl CloudCache {
    fn get(&self, key: &str) -> Option<Option<CloudEval>> {
        let mut entries = lock(&self.entries);
        let fresh = entries
            .get(key)
            .is_some_and(|entry| entry.stored.elapsed() < CLOUD_TTL);
        if !fresh {
            entries.remove(key);
            return None;
        }
        let entry = entries.get_mut(key)?;
        entry.used = Instant::now();
        Some(entry.value.clone())
    }

    fn set(&self, key: String, value: Option<CloudEval>) {
        let mut entries = lock(&self.entries);
        if entries.len() >= CLOUD_MAX
            && !entries.contains_key(&key)
            && let Some(oldest) = entries
                .iter()
                .min_by_key(|(_, entry)| entry.used)
                .map(|(key, _)| key.clone())
        {
            entries.remove(&oldest);
        }
        let now = Instant::now();
        entries.insert(
            key,
            CloudEntry {
                value,
                stored: now,
                used: now,
            },
        );
    }

    pub(crate) fn clear(&self) {
        lock(&self.entries).clear();
    }
}

use crate::tasks::lock;

pub async fn cloud_eval(
    lichess: &super::accounts::Lichess,
    cache: &CloudCache,
    fen: &str,
    lines: usize,
) -> CoreResult<Option<CloudEval>> {
    let key = format!("{lines}:{fen}");
    if let Some(hit) = cache.get(&key) {
        return Ok(hit);
    }
    let raw = lichess
        .client()
        .get("/api/cloud-eval", &lichess.anonymous(UsageKind::Analysis))
        .query(&[("fen", fen.to_string()), ("multiPv", lines.to_string())])
        .read_json::<Value>()
        .await;
    let raw = match raw {
        Ok(raw) => raw,
        Err(cause) if cause.kind == Some(ErrorKind::NotFound) => {
            cache.set(key, None);
            return Ok(None);
        }
        Err(cause) => return Err(cause),
    };
    let data = decode_cloud(&raw)?;
    let mut result_lines = Vec::new();
    for (index, pv) in data.pvs.iter().enumerate() {
        let trimmed = js::trim(&pv.moves);
        let moves: Vec<&str> = split_whitespace(trimmed).into_iter().take(30).collect();
        let legal = replay::replay_positions(fen, &moves)
            .len()
            .saturating_sub(1);
        if legal < 1 {
            continue;
        }
        result_lines.push(CloudLine {
            rank: index as u32 + 1,
            depth: data.depth,
            cp: pv.cp.0,
            mate: pv.cp.0.is_none().then_some(pv.mate.0).flatten(),
            pv: moves[..legal].iter().map(|m| m.to_string()).collect(),
        });
    }
    let result = CloudEval {
        fen: fen.to_string(),
        depth: data.depth,
        knodes: data.knodes,
        lines: result_lines,
    };
    cache.set(key, Some(result.clone()));
    Ok(Some(result))
}

#[derive(Deserialize)]
struct CloudPv {
    #[serde(default)]
    cp: Loose<i64>,
    #[serde(default)]
    mate: Loose<i64>,
    moves: String,
}

#[derive(Deserialize)]
struct CloudData {
    depth: u64,
    knodes: u64,
    pvs: Vec<CloudPv>,
}

fn decode_cloud(raw: &Value) -> CoreResult<CloudData> {
    read::<CloudData>(raw)
        .filter(|data| {
            data.pvs.len() <= 5
                && data
                    .pvs
                    .iter()
                    .all(|pv| pv.moves.len() <= 2000 && (pv.cp.0.is_some() || pv.mate.0.is_some()))
        })
        .ok_or_else(|| CoreError::new("Lichess sent an unreadable cloud evaluation."))
}

#[doc(hidden)]
pub trait LookupCache: Send + Sync {
    fn read<'a>(
        &'a self,
        key: &'a str,
    ) -> futures_util::future::BoxFuture<'a, CoreResult<Option<Value>>>;
    fn write<'a>(
        &'a self,
        key: &'a str,
        value: &'a Value,
    ) -> futures_util::future::BoxFuture<'a, CoreResult<()>>;
}

fn fresh_ms(kind: Kind) -> i64 {
    match kind {
        Kind::Opening => 86_400_000,
        Kind::Masters | Kind::Tablebase => 30 * 86_400_000,
        Kind::Player => 3_600_000,
        Kind::Database => 0,
    }
}

fn max_bytes(kind: Kind) -> usize {
    match kind {
        Kind::Player => 4_000_000,
        _ => 512_000,
    }
}

#[derive(Clone, Debug)]
#[doc(hidden)]
pub struct Endpoints {
    pub explorer: String,
    pub tablebase: String,
    pub wikibooks: String,
}

impl Endpoints {
    pub(crate) fn at(origin: &str) -> Endpoints {
        Endpoints {
            explorer: format!("{origin}/explorer"),
            tablebase: format!("{origin}/tablebase"),
            wikibooks: format!("{origin}/wikibooks/w/api.php"),
        }
    }
}

impl Default for Endpoints {
    fn default() -> Endpoints {
        Endpoints {
            explorer: crate::sources::LICHESS_EXPLORER.url.into(),
            tablebase: crate::sources::LICHESS_TABLEBASE.url.into(),
            wikibooks: crate::sources::WIKIBOOKS.url.into(),
        }
    }
}

type Pending = watch::Receiver<Option<Result<PositionLookup, CoreError>>>;

pub struct PositionLookups {
    http: crate::net::Http,
    wikibooks: String,
    explorer: LichessClient,
    tablebase: LichessClient,
    cache: Arc<dyn LookupCache>,
    now: Clock,
    pending: Mutex<HashMap<String, Pending>>,
    login: Option<Arc<dyn ExplorerLogin>>,
    lifetime: CancellationToken,
    timeout: Duration,
}

struct PendingLookup<'a> {
    pending: &'a Mutex<HashMap<String, Pending>>,
    key: String,
}

impl Drop for PendingLookup<'_> {
    fn drop(&mut self) {
        lock(self.pending).remove(&self.key);
    }
}

#[doc(hidden)]
pub trait ExplorerLogin: Send + Sync {
    fn token(&self) -> BoxFuture<'_, CoreResult<Option<String>>>;
}

impl PositionLookups {
    pub fn new(
        host: Arc<dyn Host>,
        http: impl Into<crate::net::Http>,
        endpoints: Endpoints,
        cache: Arc<dyn LookupCache>,
        now: Clock,
        lifetime: CancellationToken,
        timeout: Duration,
    ) -> PositionLookups {
        let http: crate::net::Http = http.into();
        let client = |base: &str| {
            let policy =
                Policy::for_lookups(Arc::clone(&host), http.clone(), lifetime.clone(), timeout);
            LichessClient::with_base(base, policy)
        };
        PositionLookups {
            explorer: client(&endpoints.explorer),
            tablebase: client(&endpoints.tablebase),
            http,
            wikibooks: endpoints.wikibooks,
            cache,
            now,
            pending: Mutex::new(HashMap::new()),
            login: None,
            lifetime,
            timeout,
        }
    }

    #[doc(hidden)]
    pub fn with_login(mut self, login: Arc<dyn ExplorerLogin>) -> PositionLookups {
        self.login = Some(login);
        self
    }

    async fn until_closed<T>(&self, work: impl Future<Output = CoreResult<T>>) -> CoreResult<T> {
        tokio::select! {
            biased;
            _ = self.lifetime.cancelled() => Err(CoreError::aborted(CANCELLED)),
            result = work => result,
        }
    }

    async fn explorer_get(&self, path: &str) -> CoreResult<Request<'_>> {
        Ok(self.explorer.get(path, &self.explorer_auth().await?))
    }

    async fn explorer_auth(&self) -> CoreResult<Auth> {
        let auth = self.explorer.anonymous(UsageKind::Analysis);
        let Some(login) = &self.login else {
            return Ok(auth);
        };
        let token = login
            .token()
            .await?
            .ok_or_else(|| CoreError::new(CONNECT_EXPLORER).with_kind(ErrorKind::Login))?;
        Ok(auth.with_token(token))
    }

    pub async fn lookup(
        &self,
        kind: Kind,
        fen: &str,
        options: Option<&LookupOptions>,
    ) -> CoreResult<PositionLookup> {
        self.until_closed(self.lookup_inner(kind, fen, options))
            .await
    }

    async fn lookup_inner(
        &self,
        kind: Kind,
        fen: &str,
        options: Option<&LookupOptions>,
    ) -> CoreResult<PositionLookup> {
        let options = normalize_options(kind, options.unwrap_or(&LookupOptions::default()))?;
        let variant = options.variant.unwrap_or_default();
        if !is_legal_position(variant, fen) {
            return Err(CoreError::new("That position is not legal."));
        }
        if kind == Kind::Tablebase {
            let covered = kchess_domain::rules::setup_start(variant, fen).is_some_and(|pos| {
                position::tablebase_covers(&pos, position::LICHESS_TABLEBASE_PIECES)
            });
            if !covered {
                return Err(CoreError::new(
                    "Tablebases cover positions with up to seven pieces and no castling rights.",
                ));
            }
        }
        let key = lookup_key(kind, variant, &filters_json(kind, &options), fen);
        let candidate = decode_cached(self.cache.read(&key).await?.as_ref());
        let saved = candidate.filter(|candidate| {
            candidate.fen == fen
                && candidate.kind == kind
                && candidate.moves.iter().all(|entry| {
                    legal_san(variant, fen, &entry.uci).as_deref() == Some(entry.san.as_str())
                })
        });
        if let Some(saved) = &saved
            && (self.now)() - saved.fetched_at < fresh_ms(kind)
        {
            return Ok(PositionLookup {
                saved: saved.clone(),
                cached: true,
                stale: false,
                message: None,
            });
        }
        let send = loop {
            let admitted = {
                let mut pending = lock(&self.pending);
                if let Some(known) = pending.get(&key).cloned() {
                    Err(known)
                } else {
                    if pending.len() >= PENDING_MAX {
                        return Err(CoreError::new(
                            "Too many position lookups are pending. Try again shortly.",
                        ));
                    }
                    let (send, receive) = watch::channel(None);
                    pending.insert(key.clone(), receive);
                    Ok(send)
                }
            };
            match admitted {
                Ok(send) => break send,
                Err(known) => {
                    if let Some(result) = wait_for(known).await {
                        return result;
                    }
                }
            }
        };
        let _pending = PendingLookup {
            pending: &self.pending,
            key: key.clone(),
        };
        let result = self.load(kind, fen, &options, &key, saved.as_ref()).await;
        let _ = send.send(Some(result.clone()));
        result
    }

    async fn load(
        &self,
        kind: Kind,
        fen: &str,
        options: &LookupOptions,
        key: &str,
        saved: Option<&Cached>,
    ) -> CoreResult<PositionLookup> {
        let attempt = async {
            let text = self.fetch(kind, fen, options).await?;
            let body = if kind == Kind::Player {
                last_streamed_result(&text).to_string()
            } else {
                text
            };
            let raw: Value = serde_json::from_str(&body)
                .map_err(|_| CoreError::new("Position lookup returned unreadable data."))?;
            let result = if kind == Kind::Tablebase {
                tablebase_result(options.variant.unwrap_or_default(), fen, (self.now)(), &raw)?
            } else {
                explorer_result(
                    kind,
                    options.variant.unwrap_or_default(),
                    fen,
                    (self.now)(),
                    &raw,
                )?
            };
            self.cache
                .write(
                    key,
                    &serde_json::to_value(&result).map_err(|cause| {
                        CoreError::caused_by("Position lookup could not be saved.", cause)
                    })?,
                )
                .await?;
            Ok(PositionLookup {
                saved: result,
                cached: false,
                stale: false,
                message: None,
            })
        };
        match attempt.await {
            Ok(result) => Ok(result),
            Err(cause) => match saved {
                Some(saved) => Ok(PositionLookup {
                    saved: saved.clone(),
                    cached: true,
                    stale: true,
                    message: Some("Could not refresh. Showing the saved lookup.".into()),
                }),
                None => Err(cause),
            },
        }
    }

    fn query(kind: Kind, fen: &str, options: &LookupOptions) -> Vec<(&'static str, String)> {
        let mut query = Pairs::default();
        {
            query.append_pair("fen", fen);
            if kind != Kind::Tablebase {
                query.append_pair("moves", "12");
                let recent = if kind == Kind::Player { "8" } else { "0" };
                query.append_pair("recentGames", recent);
            }
            match kind {
                Kind::Opening => {
                    query.append_pair("variant", options.variant.unwrap_or_default().as_str());
                    query.append_pair(
                        "speeds",
                        &speeds(options.speeds.as_deref().unwrap_or_default()),
                    );
                    if let Some(ratings) = options.ratings.as_ref().filter(|r| !r.is_empty()) {
                        query.append_pair("ratings", &join_numbers(ratings));
                    }
                    query.append_pair("topGames", "0");
                    if let Some(since) = &options.since {
                        query.append_pair("since", since);
                    }
                }
                Kind::Masters => {
                    query.append_pair("topGames", "8");
                    if let Some(since) = &options.since {
                        query.append_pair("since", since);
                    }
                }
                Kind::Player => {
                    query.append_pair("player", options.player.as_deref().unwrap_or(""));
                    let side = options.color.unwrap_or(Color::White);
                    query.append_pair("color", color::name(side));
                    if let Some(variant) = options.variant {
                        query.append_pair("variant", variant.as_str());
                    }
                    if let Some(listed) = options.speeds.as_ref().filter(|s| !s.is_empty()) {
                        query.append_pair("speeds", &speeds(listed));
                    }
                    if let Some(modes) = options.modes.as_ref().filter(|m| !m.is_empty()) {
                        let modes: Vec<&str> = modes.iter().map(|mode| mode.as_str()).collect();
                        query.append_pair("modes", &modes.join(","));
                    }
                    if let Some(since) = &options.since {
                        query.append_pair("since", since);
                    }
                }
                Kind::Tablebase | Kind::Database => {}
            }
        }
        query.0
    }

    async fn fetch(&self, kind: Kind, fen: &str, options: &LookupOptions) -> CoreResult<String> {
        let query = PositionLookups::query(kind, fen, options);
        let failed = |cause: CoreError| lookup_error(cause, kind, options);
        let request = match kind {
            Kind::Tablebase => self.tablebase.get(
                tablebase_path(options.variant.unwrap_or_default()),
                &self.tablebase.anonymous(UsageKind::Analysis),
            ),
            Kind::Opening => self.explorer_get("/lichess").await?,
            Kind::Masters => self.explorer_get("/masters").await?,
            Kind::Player => self.explorer_get("/player").await?,
            Kind::Database => return Err(not_lichess()),
        };
        let request = request
            .query(&query)
            .max_bytes(max_bytes(kind), "Position lookup returned too much data.");
        if kind != Kind::Player {
            return request.read_text(None).await.map_err(failed);
        }
        let read = request.lane(Lane::Feed).read_text(None);
        match tokio::time::timeout(PLAYER_TIMEOUT, read).await {
            Ok(text) => text.map_err(failed),
            Err(_) => Err(timed_out()),
        }
    }

    pub async fn masters_game(&self, id: &str) -> CoreResult<String> {
        self.until_closed(self.masters_game_inner(id)).await
    }

    async fn masters_game_inner(&self, id: &str) -> CoreResult<String> {
        if !super::is_lichess_id(id) {
            return Err(CoreError::new("Invalid id."));
        }
        let text = self
            .explorer_get(&format!("/masters/pgn/{id}"))
            .await?
            .read_text(None)
            .await
            .map_err(master_game_error)?;
        if js::utf16_len(&text) > 200_000 || !text.contains('[') {
            return Err(CoreError::new("That game is not a PGN."));
        }
        Ok(text)
    }
}

fn master_game_error(cause: CoreError) -> CoreError {
    match cause.kind {
        Some(ErrorKind::RateLimited | ErrorKind::TimedOut) => cause,
        _ if cause.aborted => cause,
        Some(ErrorKind::Login) => explorer_error(cause, ""),
        _ => cause.with_message("The master game could not be loaded."),
    }
}

fn lookup_error(cause: CoreError, kind: Kind, options: &LookupOptions) -> CoreError {
    const OFFLINE: &str = "Position lookup failed. Check your connection and retry.";
    match cause.kind {
        Some(ErrorKind::Login | ErrorKind::Offline) if kind != Kind::Tablebase => {
            explorer_error(cause, OFFLINE)
        }
        Some(ErrorKind::Offline) => cause.with_message(OFFLINE),
        Some(ErrorKind::NotFound) if kind == Kind::Player => cause.with_message(format!(
            "No Lichess player named \"{}\".",
            options.player.as_deref().unwrap_or("")
        )),
        _ => cause,
    }
}

fn explorer_error(cause: CoreError, offline: &str) -> CoreError {
    match cause.kind {
        Some(ErrorKind::Login) => CoreError::new(CONNECT_EXPLORER).with_kind(ErrorKind::Login),
        Some(ErrorKind::Offline) => cause.with_message(offline),
        _ => cause,
    }
}

#[derive(Default)]
struct Pairs(Vec<(&'static str, String)>);

impl Pairs {
    fn append_pair(&mut self, key: &'static str, value: &str) {
        self.0.push((key, value.to_string()));
    }
}

fn speeds(speeds: &[Speed]) -> String {
    let names: Vec<&str> = speeds.iter().map(|speed| speed.as_str()).collect();
    names.join(",")
}

fn in_order(speeds: &[Speed]) -> Vec<Speed> {
    Speed::ALL
        .iter()
        .copied()
        .filter(|speed| speeds.contains(speed))
        .collect()
}

fn not_lichess() -> CoreError {
    CoreError::new("A game database is not on Lichess.")
}

pub(crate) fn has_tablebase(variant: Variant) -> bool {
    matches!(
        variant,
        Variant::Atomic | Variant::Antichess | Variant::Chess960
    )
}

fn tablebase_path(variant: Variant) -> &'static str {
    match variant {
        Variant::Atomic => "/atomic",
        Variant::Antichess => "/antichess",
        _ => "/standard",
    }
}

fn normalize_options(kind: Kind, options: &LookupOptions) -> CoreResult<LookupOptions> {
    let variant = options
        .variant
        .filter(|variant| *variant != Variant::Standard);
    if variant.is_some() && kind == Kind::Masters {
        return Err(CoreError::new("Masters games are standard chess only."));
    }
    match kind {
        Kind::Database => Err(not_lichess()),
        Kind::Tablebase if variant.is_some_and(|variant| !has_tablebase(variant)) => Err(
            CoreError::new("Tablebases cover standard chess, Atomic and Antichess."),
        ),
        Kind::Tablebase => Ok(LookupOptions {
            variant,
            ..LookupOptions::default()
        }),
        Kind::Masters => Ok(LookupOptions {
            since: options
                .since
                .as_ref()
                .filter(|since| !since.is_empty())
                .map(|since| since.chars().take(4).collect()),
            ..LookupOptions::default()
        }),
        Kind::Opening => Ok(LookupOptions {
            speeds: Some(
                options
                    .speeds
                    .as_deref()
                    .filter(|speeds| !speeds.is_empty())
                    .map_or_else(
                        || vec![Speed::Blitz, Speed::Rapid, Speed::Classical],
                        in_order,
                    ),
            ),
            ratings: options
                .ratings
                .as_ref()
                .filter(|r| !r.is_empty())
                .map(|ratings| {
                    EXPLORER_RATINGS
                        .iter()
                        .copied()
                        .filter(|rating| ratings.contains(rating))
                        .collect()
                }),
            since: options.since.clone(),
            variant,
            ..LookupOptions::default()
        }),
        Kind::Player => {
            let Some(player) = options.player.clone().filter(|p| !p.is_empty()) else {
                return Err(CoreError::new("Choose whose games to explore."));
            };
            Ok(LookupOptions {
                player: Some(player),
                color: Some(options.color.unwrap_or(Color::White)),
                speeds: options
                    .speeds
                    .as_deref()
                    .filter(|speeds| !speeds.is_empty())
                    .map(in_order),
                modes: options.modes.clone().filter(|modes| !modes.is_empty()),
                since: options.since.clone(),
                variant,
                ..LookupOptions::default()
            })
        }
    }
}

fn filters_json(kind: Kind, options: &LookupOptions) -> String {
    let mut fields: Vec<String> = Vec::new();
    let text = |key: &str, value: Value| format!("{}:{}", json!(key), value);
    match kind {
        Kind::Tablebase | Kind::Database => {}
        Kind::Masters => {
            if let Some(since) = &options.since {
                fields.push(text("since", json!(since)));
            }
        }
        Kind::Opening => {
            fields.push(text(
                "speeds",
                json!(options.speeds.clone().unwrap_or_default()),
            ));
            if let Some(ratings) = &options.ratings {
                fields.push(format!("\"ratings\":[{}]", join_numbers(ratings)));
            }
            if let Some(since) = &options.since {
                fields.push(text("since", json!(since)));
            }
        }
        Kind::Player => {
            fields.push(text(
                "player",
                json!(options.player.clone().unwrap_or_default()),
            ));
            fields.push(text("color", json!(options.color.map_or("", color::name))));
            if let Some(speeds) = &options.speeds {
                fields.push(text("speeds", json!(speeds)));
            }
            if let Some(modes) = &options.modes {
                fields.push(text("modes", json!(modes)));
            }
            if let Some(since) = &options.since {
                fields.push(text("since", json!(since)));
            }
        }
    }
    if let Some(variant) = &options.variant {
        fields.push(text("variant", json!(variant)));
    }
    format!("{{{}}}", fields.join(","))
}

fn join_numbers(values: &[u32]) -> String {
    let listed: Vec<String> = values.iter().map(u32::to_string).collect();
    listed.join(",")
}

fn lookup_key(kind: Kind, variant: Variant, filters: &str, fen: &str) -> String {
    let tablebase = tablebase_path(variant);
    if kind == Kind::Tablebase && tablebase != "/standard" {
        format!("{}{tablebase}:{fen}", kind.as_str())
    } else if kind == Kind::Tablebase || (kind == Kind::Opening && filters == DEFAULT_OPENING) {
        format!("{}:{fen}", kind.as_str())
    } else {
        format!("{}:{filters}:{fen}", kind.as_str())
    }
}

fn last_streamed_result(text: &str) -> &str {
    text.split('\n')
        .map(js::trim)
        .rfind(|line| !line.is_empty())
        .unwrap_or("{}")
}

fn is_legal_position(variant: Variant, fen: &str) -> bool {
    if variant == Variant::Standard {
        position::fen_problem(fen).is_none()
    } else {
        kchess_domain::rules::setup_start(variant, fen).is_some()
    }
}

fn legal_san(variant: Variant, fen: &str, uci: &str) -> Option<String> {
    let replay = replay::replay_setup(variant, fen, &[uci])?;
    replay.played.first().map(|played| played.san.clone())
}

#[derive(Deserialize)]
struct RawTablebaseMove {
    uci: Text<5>,
    category: TablebaseCategory,
    #[serde(default)]
    dtz: Option<i64>,
}

#[derive(Deserialize)]
struct RawTablebase {
    category: TablebaseCategory,
    #[serde(default)]
    dtz: Option<i64>,
    moves: Vec<RawTablebaseMove>,
}

#[derive(Deserialize)]
struct RawExplorerMove {
    uci: Text<5>,
    white: u64,
    draws: u64,
    black: u64,
}

#[derive(Deserialize)]
struct RawOpening {
    name: String,
    eco: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawExplorer {
    #[serde(default)]
    white: Option<u64>,
    #[serde(default)]
    draws: Option<u64>,
    #[serde(default)]
    black: Option<u64>,
    #[serde(default)]
    opening: Option<RawOpening>,
    moves: Vec<RawExplorerMove>,
    #[serde(default)]
    top_games: Loose<Vec<Value>>,
    #[serde(default)]
    recent_games: Loose<Vec<Value>>,
}

#[derive(Deserialize)]
struct RawGamePlayer {
    name: String,
    #[serde(default)]
    rating: Loose<f64>,
}

#[derive(Deserialize)]
struct RawExplorerGame {
    id: String,
    white: RawGamePlayer,
    black: RawGamePlayer,
    #[serde(default)]
    winner: Loose<String>,
    #[serde(default)]
    uci: Loose<String>,
    #[serde(default)]
    year: Loose<i64>,
    #[serde(default)]
    month: Loose<String>,
}

fn count(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn tablebase_result(variant: Variant, fen: &str, now: i64, raw: &Value) -> CoreResult<Cached> {
    let unreadable = || CoreError::new("Position lookup returned unreadable data.");
    let tablebase = read::<RawTablebase>(raw)
        .filter(|tablebase| tablebase.moves.len() <= MAX_MOVES)
        .ok_or_else(unreadable)?;
    let mut moves = Vec::with_capacity(tablebase.moves.len());
    for item in tablebase.moves {
        let san = legal_san(variant, fen, &item.uci)
            .ok_or_else(|| CoreError::new("Position lookup returned an illegal move."))?;
        moves.push(LookupMove {
            uci: item.uci.into(),
            san,
            category: Some(item.category),
            dtz: Some(item.dtz),
            ..LookupMove::default()
        });
    }
    Ok(Cached {
        kind: Kind::Tablebase,
        fen: fen.to_string(),
        fetched_at: now,
        total: None,
        opening: None,
        category: Some(tablebase.category),
        dtz: Some(tablebase.dtz),
        games: None,
        moves,
    })
}

fn explorer_result(
    kind: Kind,
    variant: Variant,
    fen: &str,
    now: i64,
    raw: &Value,
) -> CoreResult<Cached> {
    let unreadable = || CoreError::new("Position lookup returned unreadable data.");
    let explorer = read::<RawExplorer>(raw)
        .filter(|explorer| {
            explorer.moves.len() <= MAX_MOVES
                && explorer
                    .opening
                    .as_ref()
                    .is_none_or(|opening| opening.name.chars().count() <= 200)
        })
        .ok_or_else(unreadable)?;
    let opening = explorer
        .opening
        .map(|opening| format!("{} · {}", opening.eco, opening.name));
    let mut moves = Vec::with_capacity(explorer.moves.len());
    for item in explorer.moves {
        let san = legal_san(variant, fen, &item.uci)
            .ok_or_else(|| CoreError::new("Position lookup returned an illegal move."))?;
        moves.push(LookupMove {
            uci: item.uci.into(),
            san,
            white: Some(count(item.white)),
            draws: Some(count(item.draws)),
            black: Some(count(item.black)),
            ..LookupMove::default()
        });
    }
    let mut listed: Vec<Value> = Vec::new();
    for games in [explorer.top_games.0, explorer.recent_games.0]
        .into_iter()
        .flatten()
    {
        if games.len() > MAX_CACHED_GAMES {
            return Err(unreadable());
        }
        listed.extend(games);
    }
    listed.truncate(12);
    let games = listed
        .iter()
        .map(|game| explorer_game(game, variant, fen).ok_or_else(unreadable))
        .collect::<CoreResult<Vec<_>>>()?;
    let total = [explorer.white, explorer.draws, explorer.black]
        .into_iter()
        .map(|n| count(n.unwrap_or(0)))
        .fold(0i64, i64::saturating_add);
    Ok(Cached {
        kind,
        fen: fen.to_string(),
        fetched_at: now,
        total: (total > 0).then_some(total),
        opening,
        category: None,
        dtz: None,
        games: Some(games),
        moves,
    })
}

fn explorer_game(game: &Value, variant: Variant, fen: &str) -> Option<ExplorerGame> {
    let game: RawExplorerGame = read(game)?;
    let id_ok = super::is_lichess_id(&game.id);
    let names_ok = [&game.white.name, &game.black.name]
        .iter()
        .all(|name| name.chars().count() <= 80);
    if !id_ok || !names_ok {
        return None;
    }
    Some(ExplorerGame {
        id: game.id,
        white: game.white.name,
        black: game.black.name,
        white_rating: game.white.rating.0,
        black_rating: game.black.rating.0,
        winner: game.winner.0.as_deref().and_then(color::from_name),
        san: game
            .uci
            .0
            .filter(|uci| uci.len() <= 5)
            .and_then(|uci| legal_san(variant, fen, &uci)),
        year: game.year.0,
        month: game.month.0,
    })
}

fn decode_cached(raw: Option<&Value>) -> Option<Cached> {
    let cached: Cached = read(raw?)?;
    let fits = cached.fen.len() <= 100
        && cached.fetched_at >= 0
        && cached.moves.len() <= MAX_MOVES
        && cached
            .moves
            .iter()
            .all(|entry| entry.uci.len() <= 5 && entry.san.len() <= 32)
        && cached
            .games
            .as_ref()
            .is_none_or(|games| games.len() <= MAX_CACHED_GAMES);
    fits.then_some(cached)
}

async fn wait_for(mut receiver: Pending) -> Option<CoreResult<PositionLookup>> {
    loop {
        if let Some(result) = receiver.borrow().clone() {
            return Some(result);
        }
        receiver.changed().await.ok()?;
    }
}
