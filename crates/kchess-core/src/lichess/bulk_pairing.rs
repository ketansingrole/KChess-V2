//! Bulk pairings (`/api/bulk-pairing`): games Lichess creates at once between pairs of players,
//! scheduled by an organiser. Lichess takes each player's own login, so the players are the
//! accounts connected here; and starting a game's clocks (`/api/challenge/{id}/start-clocks`)
//! takes both of its players' logins.
//!
//! Scheduling is never sent twice: an answer lost on the way, or a failure Lichess may have acted
//! on, is settled by reading the account's pairings for the one it made. 2026-12-03: it said
//! "Couldn't reach Lichess" of games Lichess had scheduled, and scheduling them again made each
//! game twice (`simulation::bulk`).

use serde::Deserialize;

use super::accounts::{Lichess, Reply, path_segment};
use super::client::{Auth, TextLimit};
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_contracts::types::{BulkClock, BulkGame, BulkPairing, NewBulkPairing, UsageKind};

/// A bulk pairing's games: up to 500, a few kilobytes each.
const GAMES_LIMIT: TextLimit<'static> = TextLimit {
    utf16_units: 20_000_000,
    message: "The bulk pairing's games are too large to download.",
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawBulk {
    id: String,
    #[serde(default)]
    games: Vec<BulkGame>,
    #[serde(default)]
    variant: Option<String>,
    #[serde(default)]
    clock: Option<BulkClock>,
    #[serde(default)]
    rated: bool,
    #[serde(default)]
    pair_at: i64,
    #[serde(default)]
    paired_at: Option<i64>,
    #[serde(default)]
    start_clocks_at: Option<i64>,
    #[serde(default)]
    scheduled_at: i64,
}

impl From<RawBulk> for BulkPairing {
    fn from(raw: RawBulk) -> BulkPairing {
        BulkPairing {
            id: raw.id,
            games: raw.games,
            variant: raw.variant.unwrap_or_else(|| "standard".into()),
            clock: raw.clock,
            rated: raw.rated,
            pair_at: raw.pair_at,
            paired_at: raw.paired_at,
            start_clocks_at: raw.start_clocks_at,
            scheduled_at: raw.scheduled_at,
        }
    }
}

#[derive(Deserialize)]
struct RawBulks {
    bulks: Vec<RawBulk>,
}

fn bulk_path(id: &str) -> String {
    format!("/api/bulk-pairing/{}", path_segment(id))
}

/// How far apart this machine's clock and Lichess's may be, for the pairing a lost answer made.
const CLOCK_SKEW_MS: i64 = 5 * 60_000;
/// How long the account's pairings are read again, while they fail, to settle a lost answer.
const SETTLE_FOR: std::time::Duration = std::time::Duration::from_secs(30);
const SETTLE_RETRY: super::stream::Backoff = super::stream::Backoff {
    first: std::time::Duration::from_secs(1),
    most: std::time::Duration::from_secs(8),
};

/// Whether Lichess may have acted on a request that failed: its answer was lost or late, or
/// Lichess failed while answering it.
fn outcome_unknown(cause: &CoreError) -> bool {
    !cause.aborted
        && matches!(
            cause.kind,
            Some(ErrorKind::Offline | ErrorKind::TimedOut | ErrorKind::Unavailable)
        )
}

/// Whether `bulk` is the pairing `pairing` made, sent at `sent_at` on this machine's clock: the
/// same games in the same order, at the time it asked for, scheduled since it was sent.
fn made_by(bulk: &RawBulk, pairing: &NewBulkPairing, sent_at: i64) -> bool {
    let same_games = bulk.games.len() == pairing.pairs.len()
        && bulk.games.iter().zip(&pairing.pairs).all(|(game, pair)| {
            game.white.eq_ignore_ascii_case(&pair.white)
                && game.black.eq_ignore_ascii_case(&pair.black)
        });
    let since = sent_at - CLOCK_SKEW_MS;
    same_games
        && bulk.clock == pairing.clock
        && bulk.scheduled_at >= since
        && pairing
            .pair_at
            .map_or(bulk.pair_at >= since, |at| bulk.pair_at == at)
}

/// A player of a pairing named as a connected account is not one.
fn not_connected(name: &str) -> CoreError {
    CoreError::new(format!("Connect @{name} in KChess to pair them.")).with_kind(ErrorKind::Refused)
}

impl Lichess {
    /// The stored logins of `names`, each a connected account.
    async fn players_logins(&self, names: &[&str]) -> CoreResult<Vec<String>> {
        let connected = self.connected_accounts().await?;
        let mut logins = Vec::with_capacity(names.len());
        for name in names {
            let account = connected
                .iter()
                .find(|known| known.eq_ignore_ascii_case(name))
                .ok_or_else(|| not_connected(name))?;
            let token = self
                .stored_login(account)
                .await?
                .ok_or_else(|| not_connected(name))?;
            logins.push(token);
        }
        Ok(logins)
    }

    /// The bulk pairings `account` scheduled. Needs `challenge:bulk`.
    pub async fn bulk_pairings(&self, account: &str) -> CoreResult<Reply<Vec<BulkPairing>>> {
        self.as_account(account, UsageKind::Tournament, |auth| async move {
            let raw: RawBulks = self
                .client()
                .get("/api/bulk-pairing", &auth)
                .read_json()
                .await?;
            Ok(raw.bulks.into_iter().map(BulkPairing::from).collect())
        })
        .await
    }

    pub async fn bulk_pairing(&self, account: &str, id: &str) -> CoreResult<Reply<BulkPairing>> {
        self.as_account(account, UsageKind::Tournament, |auth| async move {
            let raw: RawBulk = self.client().get(&bulk_path(id), &auth).read_json().await?;
            Ok(BulkPairing::from(raw))
        })
        .await
    }

    /// Schedules `pairing`, run by `account`, with every player's login. Lichess takes all of
    /// its games or none, and says why when it refuses.
    pub async fn create_bulk_pairing(
        &self,
        account: &str,
        pairing: &NewBulkPairing,
    ) -> CoreResult<Reply<BulkPairing>> {
        let names: Vec<&str> = pairing
            .pairs
            .iter()
            .flat_map(|pair| [pair.white.as_str(), pair.black.as_str()])
            .collect();
        let logins = self.players_logins(&names).await?;
        let players = logins
            .chunks(2)
            .map(|pair| pair.join(":"))
            .collect::<Vec<_>>()
            .join(",");
        let mut form = vec![
            ("players", players),
            ("rated", pairing.rated.to_string()),
            ("variant", pairing.variant.as_str().to_string()),
        ];
        if let Some(clock) = pairing.clock {
            form.push(("clock.limit", clock.limit.to_string()));
            form.push(("clock.increment", clock.increment.to_string()));
        }
        if let Some(days) = pairing.days {
            form.push(("days", days.to_string()));
        }
        if let Some(fen) = &pairing.fen {
            form.push(("fen", fen.clone()));
        }
        if let Some(at) = pairing.pair_at {
            form.push(("pairAt", at.to_string()));
        }
        if let Some(at) = pairing.start_clocks_at {
            form.push(("startClocksAt", at.to_string()));
        }
        if let Some(message) = &pairing.message {
            form.push(("message", message.clone()));
        }
        if !pairing.rules.is_empty() {
            let rules: Vec<&str> = pairing.rules.iter().map(|rule| rule.key()).collect();
            form.push(("rules", rules.join(",")));
        }
        self.as_account(account, UsageKind::Tournament, |auth| async move {
            let sent_at = crate::time::now_ms();
            let sent = self
                .client()
                .post("/api/bulk-pairing", &auth)
                .form(&form)
                .read_json::<RawBulk>()
                .await;
            match sent {
                Ok(raw) => Ok(BulkPairing::from(raw)),
                Err(cause) if outcome_unknown(&cause) => {
                    self.settle_schedule(&auth, pairing, sent_at, cause).await
                }
                Err(cause) => Err(cause),
            }
        })
        .await
    }

    /// The pairing a schedule whose outcome is unknown made, read from the account's pairings;
    /// `cause` when it made none, and an error saying so when the pairings cannot be read.
    async fn settle_schedule(
        &self,
        auth: &Auth,
        pairing: &NewBulkPairing,
        sent_at: i64,
        cause: CoreError,
    ) -> CoreResult<BulkPairing> {
        let (mut failures, mut waited) = (0, std::time::Duration::ZERO);
        loop {
            let listed = self
                .client()
                .get("/api/bulk-pairing", auth)
                .read_json::<RawBulks>()
                .await;
            match listed {
                Ok(listed) => {
                    return match listed
                        .bulks
                        .into_iter()
                        .find(|bulk| made_by(bulk, pairing, sent_at))
                    {
                        Some(made) => Ok(BulkPairing::from(made)),
                        None => Err(cause),
                    };
                }
                Err(read)
                    if !(outcome_unknown(&read) || read.kind == Some(ErrorKind::RateLimited))
                        || waited >= SETTLE_FOR =>
                {
                    return Err(CoreError::new(
                        "Lichess may have scheduled these games. Check the list before \
                         scheduling them again.",
                    )
                    .with_kind(ErrorKind::Unavailable));
                }
                Err(_) => {}
            }
            let wait = SETTLE_RETRY.after(failures);
            tokio::time::sleep(wait).await;
            (failures, waited) = (failures + 1, waited + wait);
        }
    }

    /// Cancels a bulk pairing whose games are not yet created.
    pub async fn cancel_bulk_pairing(&self, account: &str, id: &str) -> CoreResult<Reply<bool>> {
        self.as_account(account, UsageKind::Tournament, |auth| async move {
            self.client().delete(&bulk_path(id), &auth).send().await?;
            Ok(true)
        })
        .await
    }

    /// Starts every clock of a bulk pairing's games now.
    pub async fn start_bulk_pairing_clocks(
        &self,
        account: &str,
        id: &str,
    ) -> CoreResult<Reply<bool>> {
        self.as_account(account, UsageKind::Tournament, |auth| async move {
            let path = format!("{}/start-clocks", bulk_path(id));
            self.client().post(&path, &auth).send().await?;
            Ok(true)
        })
        .await
    }

    /// A bulk pairing's games as PGN, with their clocks and openings.
    pub async fn bulk_pairing_games(&self, account: &str, id: &str) -> CoreResult<Reply<String>> {
        self.as_account(account, UsageKind::Tournament, |auth| async move {
            let path = format!("{}/games", bulk_path(id));
            self.client()
                .get(&path, &auth)
                .query(&[("clocks", "true"), ("opening", "true")])
                .accept("application/x-chess-pgn")
                .read_text(Some(GAMES_LIMIT))
                .await
        })
        .await
    }

    /// Starts a game's clocks now, with both players' logins. Lichess takes them in the query;
    /// a failed request's log leaves the query out.
    pub async fn start_game_clocks(
        &self,
        game: &str,
        white: &str,
        black: &str,
    ) -> CoreResult<Reply<bool>> {
        let logins = self.players_logins(&[white, black]).await?;
        self.as_account(white, UsageKind::Play, |auth| async move {
            let path = format!("/api/challenge/{}/start-clocks", path_segment(game));
            self.client()
                .post(&path, &auth)
                .query(&[("token1", &logins[0]), ("token2", &logins[1])])
                .send()
                .await?;
            Ok(true)
        })
        .await
    }
}
