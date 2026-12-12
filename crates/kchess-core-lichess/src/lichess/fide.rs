//! Players on FIDE's rating lists, as Lichess serves them from FIDE's public downloads: a search
//! by name, one player by FIDE id and their rating history. All public. A player and a history
//! are cached as a Lichess profile is, so a card opened again reads from memory, and offline from
//! the last copy kept.

use serde::Deserialize;
use serde_json::Value;

use super::accounts::{Lichess, path_segment};
use super::decode::{List, Loose, each};
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_contracts::types::{FidePlayer, FideRatingHistory, FideRatingPoint, UsageKind};

/// Lichess searches FIDE names from this many characters, as it does its own players'.
const SEARCH_MIN: usize = 3;

/// The cache key of a FIDE player's `kind` (`player`, `ratings`). A `/` is in no Lichess
/// username, so no account's cache (`{account}:…`) holds it, and removing an account keeps it.
fn cache_key(id: u64, kind: &str) -> String {
    format!("fide/{kind}:{id}")
}

/// A FIDE player as Lichess sends one. An id and a name make a player; any other field of
/// another shape reads as absent.
#[derive(Deserialize)]
struct PlayerRaw {
    id: u64,
    name: String,
    #[serde(default)]
    title: Loose<String>,
    #[serde(default)]
    federation: Loose<String>,
    #[serde(default)]
    year: Loose<u16>,
    /// FIDE's inactivity flag: a number, set when not 0.
    #[serde(default)]
    inactive: Loose<u64>,
    #[serde(default)]
    standard: Loose<u16>,
    #[serde(default)]
    rapid: Loose<u16>,
    #[serde(default)]
    blitz: Loose<u16>,
}

/// A rating of 0 is none.
fn rating(value: &Loose<u16>) -> Option<u16> {
    value.0.filter(|rating| *rating > 0)
}

fn read_player(raw: &PlayerRaw) -> FidePlayer {
    FidePlayer {
        id: raw.id,
        name: raw.name.trim().to_string(),
        title: raw.title.0.clone().filter(|title| !title.is_empty()),
        federation: raw.federation.0.clone().unwrap_or_default(),
        year: raw.year.0.filter(|year| *year > 0),
        inactive: raw.inactive.0.is_some_and(|flag| flag != 0),
        standard: rating(&raw.standard),
        rapid: rating(&raw.rapid),
        blitz: rating(&raw.blitz),
    }
}

/// A FIDE rating history as Lichess sends it: each point a number `YYYYMMRRRR`.
#[derive(Default, Deserialize)]
struct RatingsRaw {
    #[serde(default)]
    standard: List<f64>,
    #[serde(default)]
    rapid: List<f64>,
    #[serde(default)]
    blitz: List<f64>,
}

/// `2015081568` as August 2015 at 1568; none for a number that is not a month and a rating.
fn rating_point(encoded: f64) -> Option<FideRatingPoint> {
    if !(encoded.is_finite() && encoded >= 0. && encoded.fract() == 0.) {
        return None;
    }
    let encoded = encoded as u64;
    let rating = u16::try_from(encoded % 10_000).ok()?;
    let date = encoded / 10_000;
    let year = u16::try_from(date / 100).ok()?;
    let month = u8::try_from(date % 100).ok()?;
    ((1..=12).contains(&month) && (1900..=2200).contains(&year) && rating > 0).then_some(
        FideRatingPoint {
            year,
            month,
            rating,
        },
    )
}

/// The points that read, oldest first.
fn rating_points(list: &List<f64>) -> Vec<FideRatingPoint> {
    let mut points: Vec<FideRatingPoint> = each(list).filter_map(|n| rating_point(*n)).collect();
    points.sort_by_key(|point| (point.year, point.month));
    points
}

/// "No FIDE player …" for a player Lichess does not know.
fn no_such_player(id: u64, error: CoreError) -> CoreError {
    if error.kind == Some(ErrorKind::NotFound) {
        CoreError::new(kchess_contracts::said::no_fide_player_has_the_id(
            id.to_string(),
        ))
        .with_kind(ErrorKind::NotFound)
    } else {
        error
    }
}

fn unreadable(what: &str) -> CoreError {
    CoreError::new(kchess_contracts::said::lichess_sent_an_unreadable_fide(
        what.to_string(),
    ))
}

impl Lichess {
    /// The FIDE players whose names match `query`; none asked for under three characters.
    pub async fn search_fide_players(&self, query: &str) -> CoreResult<Vec<FidePlayer>> {
        let query = query.trim();
        if query.chars().count() < SEARCH_MIN {
            return Ok(Vec::new());
        }
        let body: List<PlayerRaw> = self
            .client()
            .get("/api/fide/player", &self.anonymous(UsageKind::Profile))
            .query(&[("q", query)])
            .read_json()
            .await?;
        Ok(each(&body).map(read_player).collect())
    }

    /// A FIDE player by their FIDE id.
    pub async fn fide_player(&self, id: u64) -> CoreResult<FidePlayer> {
        let raw = self
            .cached_fetch(&cache_key(id, "player"), "", || async {
                self.client()
                    .get(
                        &format!("/api/fide/player/{}", path_segment(&id.to_string())),
                        &self.anonymous(UsageKind::Profile),
                    )
                    .read_json::<Value>()
                    .await
                    .map_err(|failure| no_such_player(id, failure))
            })
            .await?;
        let player: PlayerRaw = serde_json::from_value(raw).map_err(|_| unreadable("player"))?;
        Ok(read_player(&player))
    }

    /// A FIDE player's rating history in standard, rapid and blitz.
    pub async fn fide_ratings(&self, id: u64) -> CoreResult<FideRatingHistory> {
        let raw = self
            .cached_fetch(&cache_key(id, "ratings"), "", || async {
                self.client()
                    .get(
                        &format!("/api/fide/player/{}/ratings", path_segment(&id.to_string())),
                        &self.anonymous(UsageKind::Profile),
                    )
                    .read_json::<Value>()
                    .await
                    .map_err(|failure| no_such_player(id, failure))
            })
            .await?;
        let history: Loose<RatingsRaw> = serde_json::from_value(raw).unwrap_or_default();
        let history = history.0.ok_or_else(|| unreadable("rating history"))?;
        Ok(FideRatingHistory {
            standard: rating_points(&history.standard),
            rapid: rating_points(&history.rapid),
            blitz: rating_points(&history.blitz),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each point is a year, a month and a rating, as Lichess's spec decodes them.
    #[test]
    fn rating_points_are_a_month_and_a_rating() {
        assert_eq!(
            rating_point(2015081568.),
            Some(FideRatingPoint {
                year: 2015,
                month: 8,
                rating: 1568
            })
        );
        for refused in [2015131568., 2015001568., 2015081568.5, -1., 2015080000.] {
            assert_eq!(rating_point(refused), None, "{refused}");
        }
    }
}
